//! Stops the engine crashing when a player-movement trace walks collision
//! data left over from the previous map (issue #384), and freezing when a
//! trace starts or ends nowhere (issue #2407).
//!
//! ## The crash
//!
//! `playdemo` of an HLTV demo on some maps (dod_anzio, dod_harrington) right
//! after a demo on any other map crashes the engine while the new map loads:
//!
//! ```text
//! CRASH: stack overflow (0xc00000fd) at hw.dll+0x6c839
//!   [esp+0x024] hw.dll+0x6c9a5   (repeated all the way down the stack)
//! ```
//!
//! or, less often, an access violation at `hw.dll+0x6c8d1` reading an address
//! nowhere near any map data. Both are inside `PM_RecursiveHullCheck`
//! (`hw.dll+0x6c830`), the recursive clip-hull trace that `_PM_PlayerTrace`
//! (`+0x6bf00`, the shared worker behind `PM_PlayerTrace` and
//! `PM_PlayerTraceEx`) runs once per physent. It happens in the plain game
//! with nothing injected, and on the stock 25th Anniversary engine too.
//!
//! The hull it is handed is not the new map's. Both crash records' hull
//! pointers (`hw.dll+0xefb140`, `+0xf123d0`) sit exactly 242 `model_t`s
//! (392 bytes each) apart, so both are hulls inside the engine's static model
//! table, and anzio's own hulls are valid and at most 44 levels deep (checked
//! offline). The likely story: a physent still points at a brush model from
//! the previous map, whose `model_t` survives the map change but whose
//! clipnodes and planes pointed into hunk memory the new map has since reused.
//! Walking that finds either a loop, which recurses until the stack runs out
//! (`+0x6c839`), or a garbage plane number, which reads unmapped memory
//! (`+0x6c8d1`). Why only some maps' HLTV demos, and only through `playdemo`,
//! is still open; see the issue.
//!
//! ## The freeze
//!
//! The function's last step backs a hit out of the solid it is in, a tenth at a
//! time, until the point is clear or the fraction goes below 0. With a start or
//! end point that is not a number every sum is not a number either, no compare
//! is ever true, and the loop never ends: the game thread spins, alive, and
//! takes no more commands. A point that is a number but near a float's largest
//! does the same once a sum overflows. Seen on the 25th Anniversary build, from
//! particleman's collision trace: a snowflake with an unset start time (#1369,
//! fixed at its source in `map_weather/snow_time.rs`) and one of DoD's ordinary
//! particles made without a position (#2407). The points reach here as they
//! are, so one check covers every effect with the same fault, known or not. The
//! particle itself stays where it was, nowhere, and unseen.
//!
//! ## The fix: refuse what a real trace never has
//!
//! One detour on the function's entry, which every level of the recursion goes
//! through (it calls itself at its own address). Before the game's code runs,
//! the stub checks four things, and on any failure returns 0 -- the
//! function's own "stop here" result, which every caller already handles by
//! ending the trace -- instead of reading the node:
//!
//! 1. **Stack left.** Under [`STACK_MARGIN`] bytes between `esp` and the
//!    thread's stack floor (`fs:[0xE0C]`, the TEB's `DeallocationStack`) means
//!    a loop: a valid hull is at most a few dozen levels deep, one level costs
//!    80 bytes, and the stack is 1 MiB. Measuring the stack rather than
//!    counting depth needs no return hook, and it is exactly the thing that
//!    runs out.
//! 2. **The node number** is inside the hull's own `firstclipnode ..=
//!    lastclipnode`. Quake's `SV_RecursiveHullCheck` made this check (with a
//!    `Sys_Error`), and GoldSrc kept it in `PM_HullPointContents`
//!    (`+0x6b810`), which walks the same hulls -- so real map data always
//!    passes it. GoldSrc dropped it from this one function.
//! 3. **The node's plane number** is under [`MAX_PLANE`], far above any real
//!    map (`MAX_MAP_PLANES` is 32767) and far below the garbage that crashed.
//! 4. **The start and end points** are somewhere: each of the six coordinates is
//!    a number under [`POINT_LIMIT`], far beyond any map and far below what
//!    overflows. A NaN and an infinity compare above it.
//!
//! Leaf numbers (negative) and hulls with no clipnodes at all
//! (`firstclipnode >= lastclipnode`, the function's own early-out) go straight
//! to the game's code, unchecked, as before. The stub only touches `eax`,
//! `ecx`, `edx` and the flags, all of which a cdecl callee may clobber, and a
//! leaf never gets past `eax`.
//!
//! A refused trace reports whatever it had found so far -- usually "start
//! solid", which `_PM_PlayerTrace` starts every trace as. For a stale hull
//! that is one bad trace against a model that isn't really there, during a
//! load; for a lost particle it is every trace that particle makes.
//!
//! It is on by default, like `tempent_fix`, because it only acts where the
//! engine would otherwise crash or freeze. `GOLDSRC_HOOKS_HULL_TRACE_GUARD=0`
//! turns it off for a session.
//!
//! ## Both engines
//!
//! Analysis subjects: the pre-Anniversary `hw.dll` (1,641,376 bytes), where the
//! function is at `+0x6c830`, and the 25th Anniversary `hw.dll` (3,598,176
//! bytes), which has the same bug at `+0x1e2540`. The Anniversary build
//! compiles it with a stack cookie and `sub esp, 0x3c` rather than `0x20`, so
//! it has its own signature and its own six stolen bytes ([`BUILDS`]);
//! everything the stub reads -- the arguments at `[esp+4]` and `[esp+8]`, the
//! points at `[esp+0x14]` and `[esp+0x18]`, the hull's layout, cdecl with 7
//! arguments -- is the same in both. The stub runs before the prologue, so it
//! never meets the cookie.
//!
//! The Anniversary engine's other near-copy, `+0x237540`, is
//! `SV_RecursiveHullCheck` ("SV_RecursiveHullCheck: bad node number"), not a
//! second `PM_RecursiveHullCheck`. The pre-Anniversary engine has it too
//! (`+0xc6a90`), and it is left alone on both: it already refuses an
//! out-of-range node (with a `Sys_Error`), and every #384 crash so far was in
//! the PM function.
//!
//! `tools/verify_hull_trace_offsets.py` checks every fact above against each
//! binary.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::detour;
use crate::scan;

/// One engine build's `PM_RecursiveHullCheck`.
struct Build {
    name: &'static str,
    /// The function's entry, up to its first branch: the prologue the stub
    /// reproduces, then the node number's load and the leaf tests. Unique in
    /// that build's `hw.dll`, and matching nothing in the other's.
    pattern: &'static str,
    /// `push ebp; mov ebp, esp; sub esp, <locals>` -- the bytes the jump
    /// overwrites, reproduced verbatim in the stub. Not relative, and none
    /// reads the flags.
    stolen: [u8; 6],
}

/// The builds the guard knows, tried in order.
const BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        pattern: "55 8B EC 83 EC 20 8B 45 0C 53 56 57 85 C0 7D 4F 83 F8 FE 74 34 \
                  8B 4D 20 83 F8 FF C7 01 00 00 00 00",
        stolen: [0x55, 0x8b, 0xec, 0x83, 0xec, 0x20],
    },
    // The stack cookie's address and the locals' offsets are wildcards; the
    // `mov edx, [ebp+0x18]; mov ecx, [ebp+0x1c]` pair tells it apart from
    // SV_RecursiveHullCheck, whose entry loads them the other way round.
    Build {
        name: "25th Anniversary",
        pattern: "55 8B EC 83 EC 3C A1 ?? ?? ?? ?? 33 C5 89 45 FC 8B 45 0C 8B 55 18 \
                  8B 4D 1C 89 55 ?? 89 4D ?? 89 45 ?? 56 8B 75 20 57 8B 7D 08 85 C0 \
                  79 ?? 83 F8 FE 74 ?? C7 06 00 00 00 00 83 F8 FF",
        stolen: [0x55, 0x8b, 0xec, 0x83, 0xec, 0x3c],
    },
];

/// Every build steals the same number of bytes, so the stub's layout is one.
const STOLEN_LEN: usize = 6;
const _: () = assert!(STOLEN_LEN >= 5, "a jmp rel32 needs 5 bytes");

/// Stack that must be left at entry, in bytes. A 44-deep trace uses about
/// 3.5 KiB; this leaves room for everything the unwinding callers still do.
const STACK_MARGIN: u32 = 0x1_0000;

/// A plane number at or above this is garbage. Real maps stop at 32767.
const MAX_PLANE: u32 = 0x1_0000;

/// Where the stub finds the start and end points (`float *`) from `esp`: the
/// 5th and 6th arguments.
const START_ARG: u8 = 0x14;
const END_ARG: u8 = 0x18;

/// 2^64: a coordinate this far out, either way, is garbage.
const POINT_LIMIT: f32 = 18_446_744_073_709_551_616.0;
/// [`POINT_LIMIT`]'s bits as the stub compares them: shifted left once, which
/// drops the sign. Floats without it order as their bits do, with infinity and
/// the NaNs last.
const POINT_LIMIT_BITS: u32 = POINT_LIMIT.to_bits() << 1;

/// Whether to install at all -- `GOLDSRC_HOOKS_HULL_TRACE_GUARD=0` turns it off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// Where the stub jumps back to: the instruction after the stolen bytes.
static RESUME: AtomicUsize = AtomicUsize::new(0);

/// How many calls each check refused, incremented by the stub. A lost particle
/// adds several every frame, one for each model it is traced against.
static TOO_DEEP: AtomicU32 = AtomicU32::new(0);
static BAD_NODE: AtomicU32 = AtomicU32::new(0);
static BAD_PLANE: AtomicU32 = AtomicU32::new(0);
static BAD_POINT: AtomicU32 = AtomicU32::new(0);

/// The last counts written to the log, so [`poll`] only logs a change: calls
/// refused for their hull (the first three checks), and for a point.
static LOGGED_HULL: AtomicU32 = AtomicU32::new(0);
static LOGGED_POINT: AtomicU32 = AtomicU32::new(0);

/// The build the guard was installed on, for the status line.
static BUILD_NAME: Mutex<&str> = Mutex::new("");

/// Set once the jump is in. `hw.dll` never reloads, so once is enough.
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// See [`detour::Detour`] on why this is never undone.
static DETOUR: Mutex<Option<detour::Detour>> = Mutex::new(None);

/// The stub, hand-assembled. On entry `[esp+4]` is the hull, `[esp+8]` the
/// node number, and `[esp+START_ARG]` and `[esp+END_ARG]` point at the trace's
/// two ends.
///
/// ```asm
///         mov  eax, fs:[0xE0C]              ; this thread's stack floor
///         add  eax, STACK_MARGIN
///         cmp  esp, eax
///         jb   .deep
///         mov  eax, [esp+8]                 ; num
///         test eax, eax
///         jl   .game                        ; a leaf: the game's code handles it
///         mov  ecx, [esp+4]                 ; hull
///         mov  edx, [ecx+8]                 ; firstclipnode
///         cmp  edx, [ecx+0xc]               ; lastclipnode
///         jge  .game                        ; no clipnodes: the game's early-out
///         cmp  eax, edx
///         jl   .node
///         cmp  eax, [ecx+0xc]
///         jg   .node
///         mov  edx, [ecx]                   ; clipnodes
///         mov  edx, [edx+eax*8]             ; clipnodes[num].planenum
///         cmp  edx, MAX_PLANE
///         jae  .plane
///         mov  edx, POINT_LIMIT_BITS
///         mov  ecx, [esp+START_ARG]
///         mov  eax, [ecx]                   ; and [ecx+4], [ecx+8]
///         add  eax, eax                     ; without its sign
///         cmp  eax, edx                     ; too far out, or not a number
///         jae  .point
///         mov  ecx, [esp+END_ARG]           ; the same three
///         ...
/// .game:  push ebp; mov ebp, esp; sub esp, <the build's locals>
///         jmp  dword ptr [RESUME]
/// .deep:  lock inc dword ptr [TOO_DEEP]
///         jmp  .stop
/// .node:  lock inc dword ptr [BAD_NODE]
///         jmp  .stop
/// .plane: lock inc dword ptr [BAD_PLANE]
///         jmp  .stop
/// .point: lock inc dword ptr [BAD_POINT]
/// .stop:  xor  eax, eax
///         ret
/// ```
fn stub(stolen: &[u8; STOLEN_LEN], slots: &Slots) -> Vec<u8> {
    const GAME: usize = 122;
    const DEEP: usize = 134;
    const NODE: usize = 143;
    const PLANE: usize = 152;
    const POINT: usize = 161;
    const STOP: usize = 168;
    // A short jump's displacement from the end of the 2-byte jump at `at`.
    let short = |at: usize, to: usize| {
        let by = to - (at + 2);
        debug_assert!(by <= 127, "too far for a short jump");
        by as u8
    };
    let lock_inc = |counter: usize| {
        let mut code = vec![0xf0, 0xff, 0x05]; // lock inc dword ptr [abs32]
        code.extend_from_slice(&(counter as u32).to_le_bytes());
        code
    };

    let mut code = vec![0x64, 0xa1, 0x0c, 0x0e, 0x00, 0x00]; // mov eax, fs:[0xE0C]
    code.push(0x05); // add eax, imm32
    code.extend_from_slice(&STACK_MARGIN.to_le_bytes());
    code.extend_from_slice(&[0x3b, 0xe0]); // cmp esp, eax
    code.extend_from_slice(&[0x72, short(13, DEEP)]); // jb .deep
    code.extend_from_slice(&[0x8b, 0x44, 0x24, 0x08]); // mov eax, [esp+8]
    code.extend_from_slice(&[0x85, 0xc0]); // test eax, eax
    code.extend_from_slice(&[0x7c, short(21, GAME)]); // jl .game
    code.extend_from_slice(&[0x8b, 0x4c, 0x24, 0x04]); // mov ecx, [esp+4]
    code.extend_from_slice(&[0x8b, 0x51, 0x08]); // mov edx, [ecx+8]
    code.extend_from_slice(&[0x3b, 0x51, 0x0c]); // cmp edx, [ecx+0xc]
    code.extend_from_slice(&[0x7d, short(33, GAME)]); // jge .game
    code.extend_from_slice(&[0x3b, 0xc2]); // cmp eax, edx
    code.extend_from_slice(&[0x7c, short(37, NODE)]); // jl .node
    code.extend_from_slice(&[0x3b, 0x41, 0x0c]); // cmp eax, [ecx+0xc]
    code.extend_from_slice(&[0x7f, short(42, NODE)]); // jg .node
    code.extend_from_slice(&[0x8b, 0x11]); // mov edx, [ecx]
    code.extend_from_slice(&[0x8b, 0x14, 0xc2]); // mov edx, [edx+eax*8]
    code.extend_from_slice(&[0x81, 0xfa]); // cmp edx, imm32
    code.extend_from_slice(&MAX_PLANE.to_le_bytes());
    code.extend_from_slice(&[0x73, short(55, PLANE)]); // jae .plane
    code.push(0xba); // mov edx, imm32
    code.extend_from_slice(&POINT_LIMIT_BITS.to_le_bytes());
    for arg in [START_ARG, END_ARG] {
        code.extend_from_slice(&[0x8b, 0x4c, 0x24, arg]); // mov ecx, [esp+arg]
        for coordinate in [0u8, 4, 8] {
            match coordinate {
                0 => code.extend_from_slice(&[0x8b, 0x01]), // mov eax, [ecx]
                at => code.extend_from_slice(&[0x8b, 0x41, at]), // mov eax, [ecx+at]
            }
            code.extend_from_slice(&[0x03, 0xc0]); // add eax, eax
            code.extend_from_slice(&[0x3b, 0xc2]); // cmp eax, edx
            code.extend_from_slice(&[0x73, short(code.len(), POINT)]); // jae .point
        }
    }
    debug_assert_eq!(code.len(), GAME);
    code.extend_from_slice(stolen);
    code.extend_from_slice(&[0xff, 0x25]); // jmp dword ptr [abs32]
    code.extend_from_slice(&(slots.resume as u32).to_le_bytes());
    debug_assert_eq!(code.len(), DEEP);
    code.extend_from_slice(&lock_inc(slots.too_deep));
    code.extend_from_slice(&[0xeb, short(141, STOP)]); // jmp .stop
    debug_assert_eq!(code.len(), NODE);
    code.extend_from_slice(&lock_inc(slots.bad_node));
    code.extend_from_slice(&[0xeb, short(150, STOP)]); // jmp .stop
    debug_assert_eq!(code.len(), PLANE);
    code.extend_from_slice(&lock_inc(slots.bad_plane));
    code.extend_from_slice(&[0xeb, short(159, STOP)]); // jmp .stop
    debug_assert_eq!(code.len(), POINT);
    code.extend_from_slice(&lock_inc(slots.bad_point));
    debug_assert_eq!(code.len(), STOP);
    code.extend_from_slice(&[0x33, 0xc0, 0xc3]); // xor eax, eax; ret
    code
}

/// The addresses the stub reads and writes: the slot holding where to go on,
/// and each check's counter.
struct Slots {
    resume: usize,
    too_deep: usize,
    bad_node: usize,
    bad_plane: usize,
    bad_point: usize,
}

impl Slots {
    /// The guard's own.
    fn guard() -> Self {
        Self {
            resume: RESUME.as_ptr() as usize,
            too_deep: TOO_DEEP.as_ptr() as usize,
            bad_node: BAD_NODE.as_ptr() as usize,
            bad_plane: BAD_PLANE.as_ptr() as usize,
            bad_point: BAD_POINT.as_ptr() as usize,
        }
    }
}

/// Patches the trace's entry in the loaded `hw.dll`. A second call does
/// nothing.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "hull_trace_guard: off (GOLDSRC_HOOKS_HULL_TRACE_GUARD=0) -- a stale hull can still crash the engine (#384) and a particle with no position freeze it (#2407)",
            )
        };
        return;
    }
    if INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let result = crate::engine::engine_module_base()
        .ok_or_else(|| "hw.dll is not loaded yet".to_string())
        .and_then(|base| {
            check_stack_floor()?;
            install_at(base)
        });
    match result {
        Ok((detour, build, offset)) => {
            if let Ok(mut slot) = DETOUR.lock() {
                *slot = Some(detour);
            }
            if let Ok(mut name) = BUILD_NAME.lock() {
                *name = build;
            }
            INSTALLED.store(true, Ordering::Release);
            unsafe {
                crate::debug::report(&format!(
                    "hull_trace_guard: PM_RecursiveHullCheck guarded against stale hulls ({build} hw.dll, +{offset:#x}) (#384)"
                ))
            };
        }
        Err(why) => unsafe {
            crate::debug::report(&format!("hull_trace_guard: not installed -- {why}"))
        },
    }
}

/// Finds the function with the first of [`BUILDS`] whose signature matches,
/// and patches it. Returns the detour, the build's name and the offset.
fn install_at(base: usize) -> Result<(detour::Detour, &'static str, usize), String> {
    let mut misses = Vec::new();
    for build in &BUILDS {
        // Safety: `base` is a module handle the loader gave us.
        let target = match unsafe { scan::find_unique(base, build.pattern) } {
            Ok(target) => target,
            Err(why) => {
                misses.push(format!("{} signature: {why}", build.name));
                continue;
            }
        };
        // Safety: the match is inside the code section and longer than the
        // stolen bytes.
        let present = unsafe { std::slice::from_raw_parts(target as *const u8, STOLEN_LEN) };
        if present != build.stolen {
            return Err(format!(
                "expected {:02x?} at +{:#x}, found {present:02x?}",
                build.stolen,
                target - base
            ));
        }
        RESUME.store(target + STOLEN_LEN, Ordering::Release);
        let code = stub(&build.stolen, &Slots::guard());
        // Safety: the span was checked byte for byte above, and nothing
        // branches into it -- checked by tools/verify_hull_trace_offsets.py.
        let detour = unsafe { detour::install(target, STOLEN_LEN, &code) }?;
        return Ok((detour, build.name, target - base));
    }
    Err(misses.join("; "))
}

/// Confirms `fs:[0xE0C]` is this thread's stack floor, as the stub assumes,
/// by comparing it with what Windows reports.
#[cfg(target_arch = "x86")]
fn check_stack_floor() -> Result<(), String> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;
    let floor: usize;
    // Safety: a plain read of this thread's TEB.
    unsafe { core::arch::asm!("mov {}, fs:[0xE0C]", out(reg) floor, options(nostack, readonly)) };
    let (mut low, mut high) = (0usize, 0usize);
    // Safety: two out-pointers to locals.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    if floor == low {
        Ok(())
    } else {
        Err(format!(
            "fs:[0xE0C] is {floor:#x} but the stack floor is {low:#x}; the stack check would be wrong"
        ))
    }
}

#[cfg(not(target_arch = "x86"))]
fn check_stack_floor() -> Result<(), String> {
    Err("only a 32-bit x86 build can patch hw.dll".to_string())
}

/// Calls refused: for their hull, and for a point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Refused {
    hull: u32,
    point: u32,
}

impl Refused {
    fn now() -> Self {
        Self {
            hull: TOO_DEEP.load(Ordering::Relaxed)
                + BAD_NODE.load(Ordering::Relaxed)
                + BAD_PLANE.load(Ordering::Relaxed),
            point: BAD_POINT.load(Ordering::Relaxed),
        }
    }

    /// Whether each count has a line due, given what was `logged`: the first
    /// refusal and then every tenfold, like `tempent_fix`. Apart, so hundreds
    /// of stale hulls (#384) don't hide the first lost particle (#2407).
    fn due(self, logged: Self) -> (bool, bool) {
        let due = |was: u32, is: u32| is != was && crate::tempent_fix::worth_logging(was, is);
        (due(logged.hull, self.hull), due(logged.point, self.point))
    }
}

/// Logs when the guard has refused more since the last call. Runs every
/// frame from `commands::poll`; a few atomic loads when nothing happened.
pub fn poll() {
    let now = Refused::now();
    let (hull, point) = now.due(Refused {
        hull: LOGGED_HULL.load(Ordering::Relaxed),
        point: LOGGED_POINT.load(Ordering::Relaxed),
    });
    if hull {
        LOGGED_HULL.store(now.hull, Ordering::Relaxed);
        unsafe {
            crate::debug::report(&format!(
                "hull_trace_guard: stopped a trace on a previous map's hull, which the engine could not finish ({}) (#384)",
                breakdown()
            ))
        };
    }
    if point {
        LOGGED_POINT.store(now.point, Ordering::Relaxed);
        unsafe {
            crate::debug::report(&format!(
                "hull_trace_guard: stopped a trace from or to a position that is nowhere, which could have frozen the game ({}) (#2407)",
                breakdown()
            ))
        };
    }
}

/// `"12 too deep, 3 bad node, 0 bad plane, 0 bad position"`.
fn breakdown() -> String {
    format!(
        "{} too deep, {} bad node, {} bad plane, {} bad position",
        TOO_DEEP.load(Ordering::Relaxed),
        BAD_NODE.load(Ordering::Relaxed),
        BAD_PLANE.load(Ordering::Relaxed),
        BAD_POINT.load(Ordering::Relaxed)
    )
}

/// The `ds_debug_status` line, or `None` when it was never installed.
pub fn status_line() -> Option<String> {
    if !INSTALLED.load(Ordering::Relaxed) {
        return None;
    }
    let build = BUILD_NAME.lock().map(|name| *name).unwrap_or_default();
    Some(match Refused::now() {
        Refused { hull: 0, point: 0 } => {
            format!("hull-trace crash guard: on ({build} hw.dll), nothing refused")
        }
        _ => format!(
            "hull-trace crash guard: on ({build} hw.dll), refused {}",
            breakdown()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Addresses easy to spot in the bytes.
    const MARKED: Slots = Slots {
        resume: 0x1111_1111,
        too_deep: 0x2222_2222,
        bad_node: 0x3333_3333,
        bad_plane: 0x4444_4444,
        bad_point: 0x5555_5555,
    };

    #[test]
    fn the_stub_assembles_to_what_the_comment_claims() {
        let code = stub(&BUILDS[0].stolen, &MARKED);
        #[rustfmt::skip]
        assert_eq!(
            code,
            vec![
                0x64, 0xa1, 0x0c, 0x0e, 0x00, 0x00,       //  0 mov  eax, fs:[0xE0C]
                0x05, 0x00, 0x00, 0x01, 0x00,             //  6 add  eax, 0x10000
                0x3b, 0xe0,                               // 11 cmp  esp, eax
                0x72, 0x77,                               // 13 jb   .deep (134)
                0x8b, 0x44, 0x24, 0x08,                   // 15 mov  eax, [esp+8]
                0x85, 0xc0,                               // 19 test eax, eax
                0x7c, 0x63,                               // 21 jl   .game (122)
                0x8b, 0x4c, 0x24, 0x04,                   // 23 mov  ecx, [esp+4]
                0x8b, 0x51, 0x08,                         // 27 mov  edx, [ecx+8]
                0x3b, 0x51, 0x0c,                         // 30 cmp  edx, [ecx+0xc]
                0x7d, 0x57,                               // 33 jge  .game (122)
                0x3b, 0xc2,                               // 35 cmp  eax, edx
                0x7c, 0x68,                               // 37 jl   .node (143)
                0x3b, 0x41, 0x0c,                         // 39 cmp  eax, [ecx+0xc]
                0x7f, 0x63,                               // 42 jg   .node (143)
                0x8b, 0x11,                               // 44 mov  edx, [ecx]
                0x8b, 0x14, 0xc2,                         // 46 mov  edx, [edx+eax*8]
                0x81, 0xfa, 0x00, 0x00, 0x01, 0x00,       // 49 cmp  edx, 0x10000
                0x73, 0x5f,                               // 55 jae  .plane (152)
                0xba, 0x00, 0x00, 0x00, 0xbf,             // 57 mov  edx, 0xbf000000
                0x8b, 0x4c, 0x24, 0x14,                   // 62 mov  ecx, [esp+0x14]
                0x8b, 0x01,                               // 66 mov  eax, [ecx]
                0x03, 0xc0,                               // 68 add  eax, eax
                0x3b, 0xc2,                               // 70 cmp  eax, edx
                0x73, 0x57,                               // 72 jae  .point (161)
                0x8b, 0x41, 0x04,                         // 74 mov  eax, [ecx+4]
                0x03, 0xc0,                               // 77 add  eax, eax
                0x3b, 0xc2,                               // 79 cmp  eax, edx
                0x73, 0x4e,                               // 81 jae  .point (161)
                0x8b, 0x41, 0x08,                         // 83 mov  eax, [ecx+8]
                0x03, 0xc0,                               // 86 add  eax, eax
                0x3b, 0xc2,                               // 88 cmp  eax, edx
                0x73, 0x45,                               // 90 jae  .point (161)
                0x8b, 0x4c, 0x24, 0x18,                   // 92 mov  ecx, [esp+0x18]
                0x8b, 0x01,                               // 96 mov  eax, [ecx]
                0x03, 0xc0,                               // 98 add  eax, eax
                0x3b, 0xc2,                               // 100 cmp  eax, edx
                0x73, 0x39,                               // 102 jae  .point (161)
                0x8b, 0x41, 0x04,                         // 104 mov  eax, [ecx+4]
                0x03, 0xc0,                               // 107 add  eax, eax
                0x3b, 0xc2,                               // 109 cmp  eax, edx
                0x73, 0x30,                               // 111 jae  .point (161)
                0x8b, 0x41, 0x08,                         // 113 mov  eax, [ecx+8]
                0x03, 0xc0,                               // 116 add  eax, eax
                0x3b, 0xc2,                               // 118 cmp  eax, edx
                0x73, 0x27,                               // 120 jae  .point (161)
                0x55, 0x8b, 0xec, 0x83, 0xec, 0x20,       // 122 .game: the stolen bytes
                0xff, 0x25, 0x11, 0x11, 0x11, 0x11,       // 128 jmp  dword [RESUME]
                0xf0, 0xff, 0x05, 0x22, 0x22, 0x22, 0x22, // 134 .deep: lock inc [TOO_DEEP]
                0xeb, 0x19,                               // 141 jmp  .stop (168)
                0xf0, 0xff, 0x05, 0x33, 0x33, 0x33, 0x33, // 143 .node: lock inc [BAD_NODE]
                0xeb, 0x10,                               // 150 jmp  .stop (168)
                0xf0, 0xff, 0x05, 0x44, 0x44, 0x44, 0x44, // 152 .plane: lock inc [BAD_PLANE]
                0xeb, 0x07,                               // 159 jmp  .stop (168)
                0xf0, 0xff, 0x05, 0x55, 0x55, 0x55, 0x55, // 161 .point: lock inc [BAD_POINT]
                0x33, 0xc0,                               // 168 .stop: xor eax, eax
                0xc3,                                     // 170 ret
            ]
        );
    }

    #[test]
    fn each_pattern_starts_with_its_stolen_bytes() {
        for build in &BUILDS {
            let head: Vec<u8> = build
                .pattern
                .split_whitespace()
                .take(STOLEN_LEN)
                .map(|t| u8::from_str_radix(t, 16).expect("no wildcards in the stolen bytes"))
                .collect();
            assert_eq!(head, build.stolen, "{}", build.name);
            assert!(
                crate::scan::Pattern::parse(build.pattern).is_ok(),
                "{}",
                build.name
            );
        }
    }

    /// Each build's stub is the same code but for the prologue it replays.
    #[test]
    fn the_builds_stubs_differ_only_in_the_prologue() {
        let stubs: Vec<Vec<u8>> = BUILDS.iter().map(|b| stub(&b.stolen, &MARKED)).collect();
        let differ: Vec<usize> = (0..stubs[0].len())
            .filter(|&i| stubs[0][i] != stubs[1][i])
            .collect();
        // `sub esp, 0x20` against `sub esp, 0x3c`: the immediate, at 122 + 5.
        assert_eq!(differ, [127]);
        assert_eq!((stubs[0][127], stubs[1][127]), (0x20, 0x3c));
    }

    #[test]
    fn a_lost_particle_is_logged_after_hundreds_of_stale_hulls() {
        let refused = |hull, point| Refused { hull, point };
        let logged = refused(208, 0);
        assert_eq!(logged.due(logged), (false, false));
        assert_eq!(refused(208, 1).due(logged), (false, true));
        assert_eq!(refused(209, 0).due(logged), (false, false));
        assert_eq!(refused(1000, 0).due(logged), (true, false));
        assert_eq!(refused(208, 9).due(refused(208, 1)), (false, false));
        assert_eq!(refused(208, 10).due(refused(208, 1)), (false, true));
    }

    /// Runs each build's stub in front of a stand-in for the engine's function,
    /// with the arguments the engine passes.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_trace_from_or_to_nowhere_never_reaches_the_engine() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
        };
        /// `hull_t`: clipnodes, planes, first and last clipnode.
        #[repr(C)]
        struct Hull {
            clipnodes: *const [i32; 2],
            planes: *const u8,
            first: i32,
            last: i32,
        }
        type Trace = unsafe extern "C" fn(
            *const Hull,
            i32,
            f32,
            f32,
            *const [f32; 3],
            *const [f32; 3],
            *mut u8,
        ) -> i32;
        /// What the stand-in returns: the engine's own code ran.
        const RAN: i32 = 7;
        const REFUSED: i32 = 0;

        let clipnodes = [[0i32, 0]; 4];
        let hull = Hull {
            clipnodes: clipnodes.as_ptr(),
            planes: std::ptr::null(),
            first: 0,
            last: 3,
        };
        let fine = [-1024.5f32, 0.0, 4096.0];
        for build in &BUILDS {
            let resume = AtomicUsize::new(0);
            let refused = AtomicU32::new(0);
            let others = AtomicU32::new(0);
            let slots = Slots {
                resume: resume.as_ptr() as usize,
                too_deep: others.as_ptr() as usize,
                bad_node: others.as_ptr() as usize,
                bad_plane: others.as_ptr() as usize,
                bad_point: refused.as_ptr() as usize,
            };
            let mut engine = build.stolen.to_vec();
            engine.extend_from_slice(&[0xb8, RAN as u8, 0, 0, 0]); // mov eax, RAN
            engine.extend_from_slice(&[0x8b, 0xe5, 0x5d, 0xc3]); // mov esp, ebp; pop ebp; ret
            // Safety: a fresh page of our own, never freed; the detour goes on
            // its first six bytes, whole instructions nothing branches into.
            let trace: Trace = unsafe {
                let page = VirtualAlloc(
                    std::ptr::null(),
                    engine.len(),
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                );
                assert!(!page.is_null());
                std::ptr::copy_nonoverlapping(engine.as_ptr(), page as *mut u8, engine.len());
                let at = page as usize;
                resume.store(at + STOLEN_LEN, Ordering::Relaxed);
                detour::install(at, STOLEN_LEN, &stub(&build.stolen, &slots)).unwrap();
                std::mem::transmute(page)
            };
            // Safety: the stand-in reads none of its arguments, and the stub
            // reads only the hull, its nodes and the points, all alive here.
            let run = |node: i32, start: &[f32; 3], end: &[f32; 3]| unsafe {
                trace(&hull, node, 0.0, 1.0, start, end, std::ptr::null_mut())
            };

            assert_eq!(run(0, &fine, &fine), RAN, "{}", build.name);
            // Beyond any map, but nothing overflows.
            assert_eq!(run(3, &[1.8e19; 3], &[-1.8e19; 3]), RAN);
            assert_eq!(refused.load(Ordering::Relaxed), 0);

            // The issue's own position, then each coordinate of each point.
            let picture_data = [0xff47_4b53u32, 0xff6d_7979, 0xffc7_c3bf].map(f32::from_bits);
            let mut bad = vec![(picture_data, picture_data)];
            // The first of its three is a number, only far too large.
            assert!(picture_data[0].is_finite());
            let nowheres = [
                f32::NAN,
                f32::INFINITY,
                f32::NEG_INFINITY,
                picture_data[0],
                1.9e19,
            ];
            for nowhere in nowheres {
                for coordinate in 0..3 {
                    let mut point = fine;
                    point[coordinate] = nowhere;
                    bad.push((point, fine));
                    bad.push((fine, point));
                }
            }
            for (start, end) in &bad {
                assert_eq!(
                    run(0, start, end),
                    REFUSED,
                    "{} {start:?} {end:?}",
                    build.name
                );
            }
            assert_eq!(refused.load(Ordering::Relaxed) as usize, bad.len());

            // A leaf goes to the engine's code, which returns at once.
            assert_eq!(run(-1, &picture_data, &fine), RAN);
            // The older checks still answer first.
            assert_eq!(run(4, &fine, &fine), REFUSED);
            assert_eq!(others.load(Ordering::Relaxed), 1);
        }
    }
}
