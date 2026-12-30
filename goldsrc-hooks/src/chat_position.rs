//! `ds_hud_chat_move_up <px>`: draw the in-game chat this many pixels higher
//! (negative: lower), part of #266. Off by default (`0`), so a demo shows the
//! chat where the game puts it.
//!
//! ## Where the game puts it
//!
//! `CHudSayText::Draw` (`client+0x459e0`) starts the chat's first line at a
//! stored y (`+0x190f64`) and steps down one line height (`+0x190f68`) per
//! line. Nothing reads `ScreenHeight` there and there is no y literal. The
//! stored y has one writer, at the end of the chat-message handler
//! (`+0x45d10`), which recomputes it for every message:
//!
//! ```text
//!     +0x4612d  mov  eax, [esi+0x10]
//!     +0x46130  mov  ecx, esi
//!     +0x46132  or   al, 1
//!     +0x46134  mov  [esi+0x10], eax
//!     +0x46137  call +0x45ca0              ; E8 rel32  <- call moved_chat_y
//!     +0x4613c  pop  esi
//!     +0x4613d  mov  [+0x190f64], eax      ; the chat's y
//! ```
//!
//! `+0x45ca0` takes no stack arguments and ends in a plain `ret`. Not
//! spectating, it gives the screen height less 2.75 times a HUD font's height
//! (`+0x108230`, room for the HUD's number row) and 5.5 chat line heights;
//! while spectating, the top of the spectator bar less 4 px and the same 5.5
//! lines. Either way the same however many lines are showing. The drawer the chat
//! hands its lines to takes x and y as arguments (the chat passes x = 10),
//! so moving the chat moves nothing else drawn through it (#266, the
//! 2026-10-12 comment).
//!
//! ## The patch
//!
//! While the cvar is not 0, the call goes to [`moved_chat_y`], which calls
//! the stock function and subtracts the setting. At 0 the stock call is
//! written back, and a game that never asks for anything but 0 is never
//! written to. Once set, the call's five bytes are checked every frame. A
//! call into another tool's live code is never written over: the setting
//! says it is not applied, in the console, the log and `ds_debug_status`.
//! Since the y is only worked out when a message arrives, a change also shifts
//! the stored y by the difference, so a chat already on screen moves on the
//! next frame rather than at the next message.
//!
//! `client.dll` is one file, byte-identical in every install, so one pattern
//! covers both engine builds. It pins the call's `rel32` (relative within the
//! module, so not relocated) and the stored y's `mov [imm32], eax` after it.
//! `tools/verify_chat_position_offsets.py` checks the pattern, that the
//! callee ends in a plain `ret` and reads the line height, that the stored
//! y has no other writer and that `Draw` reads it, and that nothing branches
//! into the call.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};

use lock_recover::lock_or_recover;

use crate::engine;
use crate::hw_call_site::{CALL_LEN, call_bytes, call_target};
use crate::names::console_name;
use crate::scan;
use crate::setting::Cvar;

pub const NAME: &str = console_name!("hud_chat_move_up");

/// The chat where the game draws it: Studio changes nothing about a demo's
/// look unless asked (#1740).
pub const DEFAULT: &str = "0";

/// The furthest the chat moves either way, in pixels: past any screen.
pub const MAX_PIXELS: i32 = 4096;

pub static CVAR: Cvar = Cvar::new();

/// The chat-message handler's last steps: the flag write, the call, and the
/// stored y's write, with the call's `rel32` pinned.
const PATTERN: &str = "8B 46 10 8B CE 0C 01 89 46 10 E8 64 FB FF FF 5E A3 ?? ?? ?? ?? \
                       5B 81 C4 B8 08 00 00 C2 1C 00";
/// Where the call is in [`PATTERN`].
const CALL_AT: usize = 10;
/// Where the stored y's address sits in [`PATTERN`] (`mov [imm32], eax`).
const Y_AT: usize = 17;

/// The module base the cached addresses belong to.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// The call's address, 0 before a successful scan.
static ADDRESS: AtomicUsize = AtomicUsize::new(0);
/// The stored y's address.
static Y_ADDRESS: AtomicUsize = AtomicUsize::new(0);
/// The function the stock call goes to.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// A base the scan already failed on, so it isn't repeated every frame.
static FAILED_BASE: AtomicUsize = AtomicUsize::new(0);
/// The pixels [`moved_chat_y`] subtracts from the game's y.
static MOVE_UP_PX: AtomicI32 = AtomicI32::new(0);
/// How many pixels up from the game's own the stored y is now, so a change
/// shifts it by the difference.
static STORED_Y_MOVED_UP_PX: AtomicI32 = AtomicI32::new(0);
/// The pixels the cvar asks for, for the status line.
static WANT_PX: AtomicI32 = AtomicI32::new(0);
/// Set the first time the cvar is not 0, so a session that never asks for
/// it never scans.
static TOUCHED: AtomicBool = AtomicBool::new(false);
/// The last cvar value acted on, as f32 bits; NaN until then.
static SEEN: AtomicI32 = AtomicI32::new(0x7fc0_0000);
/// The call's bytes the last time they were refused, packed, with bit 63
/// set; 0 when nothing is refused. A refusal is decided once per set of
/// bytes, not every frame.
static REFUSED: AtomicU64 = AtomicU64::new(0);
/// Why the chat isn't where the cvar asks, for `ds_debug_status`; empty when
/// it is. Only the engine's thread takes it (`poll`, the status command).
static FAILURE: Mutex<String> = Mutex::new(String::new());

/// The pixels a cvar value asks for, and whether it had to be clamped:
/// rounded to the nearest pixel, at most [`MAX_PIXELS`] either way, and 0
/// for NaN.
pub(crate) fn pixels_for(raw: f32) -> (i32, bool) {
    if raw.is_nan() {
        return (0, true);
    }
    let rounded = raw.round();
    let max = MAX_PIXELS as f32;
    if rounded > max {
        (MAX_PIXELS, true)
    } else if rounded < -max {
        (-MAX_PIXELS, true)
    } else {
        (rounded as i32, false)
    }
}

/// The stored y after a move from `had` pixels up to `want`.
fn shifted_y(y: i32, had: i32, want: i32) -> i32 {
    y.wrapping_add(had).wrapping_sub(want)
}

/// [`PATTERN`]'s stock call bytes.
fn stock_call() -> [u8; CALL_LEN] {
    let tokens: Vec<&str> = PATTERN.split_whitespace().collect();
    let mut out = [0u8; CALL_LEN];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(tokens[CALL_AT + i], 16).unwrap_or(0);
    }
    out
}

/// [`PATTERN`] with its call's five bytes left open, which also finds a call
/// an earlier load of this DLL left pointing at its own function.
fn open_pattern() -> String {
    let mut tokens: Vec<&str> = PATTERN.split_whitespace().collect();
    for token in &mut tokens[CALL_AT..CALL_AT + CALL_LEN] {
        *token = "??";
    }
    tokens.join(" ")
}

/// The call's address in the module at `base`, scanning once per module.
/// `None` when this module's scan already failed (said once, when it did).
fn resolve(base: usize) -> Result<Option<usize>, String> {
    if BASE.load(Ordering::Acquire) == base {
        let cached = ADDRESS.load(Ordering::Acquire);
        if cached != 0 {
            return Ok(Some(cached));
        }
    }
    if FAILED_BASE.load(Ordering::Acquire) == base {
        return Ok(None);
    }
    let fail = |why: String| {
        FAILED_BASE.store(base, Ordering::Release);
        Err(why)
    };
    // Safety: `client_module_base` only returns a base for a mapped module,
    // and it stays mapped for the session.
    let found = match unsafe { scan::find_unique(base, &open_pattern()) } {
        Ok(found) => found,
        Err(why) => return fail(format!("could not find the chat's position call -- {why}")),
    };
    // Safety: the pattern matched, so the operand is mapped code.
    let y = unsafe { ((found + Y_AT) as *const u32).read_unaligned() } as usize;
    if !(base..base + 0x0100_0000).contains(&y) || !y.is_multiple_of(4) {
        return fail(format!(
            "the chat's y at +{:#x} is not in client.dll",
            y.wrapping_sub(base)
        ));
    }
    let address = found + CALL_AT;
    // The stock target, from the pinned bytes rather than what is there now,
    // which may be our own function from an earlier load.
    ORIGINAL.store(call_target(address, &stock_call()), Ordering::Release);
    Y_ADDRESS.store(y, Ordering::Release);
    ADDRESS.store(address, Ordering::Release);
    BASE.store(base, Ordering::Release);
    // A module scanned afresh has its own stored y, which nothing has moved.
    STORED_Y_MOVED_UP_PX.store(0, Ordering::Relaxed);
    Ok(Some(address))
}

#[cfg(target_arch = "x86")]
type ChatYFn = unsafe extern "thiscall" fn(this: *mut std::ffi::c_void) -> i32;

/// What the call goes to while the cvar is not 0: the stock function's
/// convention (`__thiscall`, no stack arguments, plain `ret`), its y moved up.
#[cfg(target_arch = "x86")]
unsafe extern "thiscall" fn moved_chat_y(this: *mut std::ffi::c_void) -> i32 {
    // Safety: `resolve` stored the stock target before the call was pointed
    // here, and it is the function the game's own call goes to.
    let original: ChatYFn = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    let y = unsafe { original(this) };
    y.wrapping_sub(MOVE_UP_PX.load(Ordering::Relaxed))
}

/// Our function's address, for the call.
#[cfg(target_arch = "x86")]
fn ours_address() -> Option<usize> {
    Some(moved_chat_y as ChatYFn as usize)
}

/// Only the 32-bit DLL patches; a host build keeps the rest for its tests.
#[cfg(not(target_arch = "x86"))]
fn ours_address() -> Option<usize> {
    None
}

/// What the call holds now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Site {
    Stock,
    Ours,
    /// A call into memory that is no longer code: one an earlier load of
    /// this DLL left, whose function is gone.
    Leftover,
    /// A call into live code that is neither the game's nor ours: another
    /// tool's hook, never written over.
    Foreign,
    NotACall,
}

/// Tells the call's bytes apart. `target_is_code` is only asked for a call
/// that is neither the stock one nor ours.
fn classify(
    present: [u8; CALL_LEN],
    stock: [u8; CALL_LEN],
    mine: [u8; CALL_LEN],
    target_is_code: impl FnOnce() -> bool,
) -> Site {
    if present == stock {
        Site::Stock
    } else if present == mine {
        Site::Ours
    } else if present[0] != 0xe8 {
        Site::NotACall
    } else if target_is_code() {
        Site::Foreign
    } else {
        Site::Leftover
    }
}

/// What one frame does about the call, for a site and the pixels wanted.
#[derive(Debug, PartialEq, Eq)]
struct Step {
    /// The stored y came from the game's own function: nothing has moved it.
    forget_move: bool,
    /// Our function is in the call, so the new value is live now and the
    /// stored y moves with it whatever the write below does.
    live_now: bool,
    /// Write the call: `Some(true)` ours, `Some(false)` the stock one.
    write: Option<bool>,
}

fn step_for(site: Site, want: i32) -> Result<Step, &'static str> {
    let moved = want != 0;
    match site {
        Site::Stock => Ok(Step {
            forget_move: true,
            live_now: false,
            write: moved.then_some(true),
        }),
        Site::Ours => Ok(Step {
            forget_move: false,
            live_now: true,
            write: (!moved).then_some(false),
        }),
        Site::Leftover => Ok(Step {
            forget_move: true,
            live_now: false,
            write: Some(moved),
        }),
        Site::Foreign => Err("another program has hooked the chat's position call; left alone"),
        Site::NotACall => Err("the chat's position call is not a call any more; left alone"),
    }
}

/// Whether `address` is in committed, executable memory.
fn is_code(address: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ,
        PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, VirtualQuery,
    };
    // Safety: VirtualQuery writes a struct we own and never faults.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let written = unsafe {
        VirtualQuery(
            address as *const std::ffi::c_void,
            &mut info,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    let exec = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    written != 0
        && info.State == MEM_COMMIT
        && info.Protect & exec != 0
        && info.Protect & PAGE_GUARD == 0
}

fn pack(bytes: [u8; CALL_LEN]) -> u64 {
    let mut out = [0u8; 8];
    out[..CALL_LEN].copy_from_slice(&bytes);
    u64::from_le_bytes(out) | 1 << 63
}

/// Puts the call at `address` in the state `want` pixels needs, keeping the
/// stored y in step. `Ok(true)` when it wrote the call. A refusal already
/// reported for the same bytes comes back as `Err(None)`.
fn apply(address: usize, want: i32) -> Result<bool, Option<String>> {
    let ours = ours_address().ok_or(Some("only the 32-bit build patches the game".to_string()))?;
    let stock = call_bytes(address, ORIGINAL.load(Ordering::Acquire));
    let mine = call_bytes(address, ours);
    // Safety: `resolve` proved the span is mapped code.
    let present: [u8; CALL_LEN] = unsafe { *(address as *const [u8; CALL_LEN]) };
    if REFUSED.load(Ordering::Relaxed) == pack(present) {
        return Err(None);
    }
    let site = classify(present, stock, mine, || {
        is_code(call_target(address, &present))
    });
    let step = match step_for(site, want) {
        Ok(step) => step,
        Err(why) => {
            REFUSED.store(pack(present), Ordering::Relaxed);
            return Err(Some(format!(
                "{why} (it holds {present:02x?}, a call to {:#x})",
                call_target(address, &present)
            )));
        }
    };
    REFUSED.store(0, Ordering::Relaxed);
    if step.forget_move {
        STORED_Y_MOVED_UP_PX.store(0, Ordering::Relaxed);
    }
    MOVE_UP_PX.store(want, Ordering::Relaxed);
    if step.live_now {
        shift_stored_y(want);
    }
    let Some(moved) = step.write else {
        return Ok(false);
    };
    if site == Site::Leftover {
        unsafe {
            crate::debug::report(&format!(
                "chat_position: replaced a call to {:#x} an earlier load left",
                call_target(address, &present)
            ))
        };
    }
    let bytes = if moved { mine } else { stock };
    // Safety: as above; written from the game's own thread between frames.
    if !unsafe { crate::patch::write_code_bytes(address, &bytes) } {
        return Err(Some(
            "could not make the chat's position call writable".into(),
        ));
    }
    if moved {
        shift_stored_y(want);
    }
    Ok(true)
}

/// Moves the chat already on screen from where it was put to `want`.
fn shift_stored_y(want: i32) {
    let had = STORED_Y_MOVED_UP_PX.swap(want, Ordering::Relaxed);
    if had == want {
        return;
    }
    let y = Y_ADDRESS.load(Ordering::Acquire) as *mut i32;
    if y.is_null() {
        return;
    }
    // Safety: `resolve` checked the address is an aligned dword inside
    // client.dll, the one the game stores the chat's y in, and only the
    // engine's thread (this one) writes it.
    unsafe { y.write(shifted_y(y.read(), had, want)) };
}

/// Keeps why the setting is not applied for `ds_debug_status`, or clears it.
/// A new reason is also said in the console and the log.
fn set_failure(why: Option<&str>) {
    let mut failure = lock_or_recover(&FAILURE);
    match why {
        Some(why) => {
            if failure.as_str() != why {
                *failure = why.to_string();
                crate::commands::console_notice(&format!("{NAME} not applied -- {why}\n"));
                unsafe { crate::debug::report(&format!("chat_position: not applied -- {why}")) };
            }
        }
        None => failure.clear(),
    }
}

/// Follows `ds_hud_chat_move_up`. Called every frame from `commands::poll`:
/// once the cvar has been set, the call's five bytes are checked every
/// frame, so a `client.dll` that comes back fresh gets the call again.
pub fn poll() {
    let Some(raw) = CVAR.value() else {
        return;
    };
    let (want, clamped) = pixels_for(raw);
    if want != 0 {
        TOUCHED.store(true, Ordering::Relaxed);
    } else if !TOUCHED.load(Ordering::Relaxed) {
        return;
    }
    let Some(base) = engine::client_module_base() else {
        return;
    };
    WANT_PX.store(want, Ordering::Relaxed);
    let bits = raw.to_bits() as i32;
    let changed = SEEN.swap(bits, Ordering::Relaxed) != bits;
    let address = match resolve(base) {
        Ok(Some(address)) => address,
        // Nothing is patched, so 0 is where the game puts it.
        Ok(None) => {
            if want == 0 {
                set_failure(None);
            }
            return;
        }
        Err(why) => {
            if want != 0 {
                set_failure(Some(&why));
            } else {
                unsafe { crate::debug::report(&format!("chat_position: {why}")) };
            }
            return;
        }
    };
    match apply(address, want) {
        Ok(wrote) => {
            set_failure(None);
            if changed || wrote {
                let note = if clamped {
                    format!(" ({raw} is past the limit of {MAX_PIXELS} either way)")
                } else {
                    String::new()
                };
                unsafe {
                    crate::debug::report(&format!(
                        "chat_position: {NAME} = {want}: the chat draws {}{note}",
                        describe(want)
                    ))
                };
            }
        }
        Err(Some(why)) => set_failure(Some(&why)),
        Err(None) => {}
    }
}

/// Where the chat is, in words.
fn describe(up: i32) -> String {
    match up {
        0 => "where the game puts it".to_string(),
        up if up > 0 => format!("{up} px higher"),
        down => format!("{} px lower", -down),
    }
}

/// The status words: the failure when there is one, else where the chat is
/// and, when known, the y its first line starts at and the game's own, or
/// that it is not drawn yet (#2001).
///
/// The game's own y is 0 only before its first chat message: the stored y
/// starts at 0 in client.dll's data and the game writes it only when a
/// message arrives, while any real y is a screen height less the HUD's rows.
/// So 0 there says the chat is not drawn yet, not that it sits at the top
/// (#2001). The test is on the game's own y, not a flag set in
/// [`moved_chat_y`], so a message that arrives through the stock call (the
/// cvar back at 0) counts too.
fn status_text(want: i32, moved: i32, failure: &str, y_now: Option<i32>) -> String {
    if !failure.is_empty() {
        return format!("{NAME} = {want}: not applied -- {failure}");
    }
    let at = y_now.map_or(String::new(), |now| match now.wrapping_add(moved) {
        0 => " (not drawn yet: the game sets its y at the first chat message)".to_string(),
        own => format!(" (first line at y {now}, the game's own {own})"),
    });
    format!("{NAME} = {want}: the chat draws {}{at}", describe(moved))
}

/// One line for `ds_debug_status`, once the cvar has been set, with the y the
/// chat's first line starts at now (the game's own is that plus the move),
/// for a test to read.
pub fn status_line() -> Option<String> {
    if !TOUCHED.load(Ordering::Relaxed) {
        return None;
    }
    let y = Y_ADDRESS.load(Ordering::Acquire) as *const i32;
    // Safety: `resolve` checked it is an aligned dword inside client.dll;
    // status runs on the engine's thread, the one that writes it.
    let y_now = (!y.is_null()).then(|| unsafe { y.read() });
    Some(status_text(
        WANT_PX.load(Ordering::Relaxed),
        STORED_Y_MOVED_UP_PX.load(Ordering::Relaxed),
        &lock_or_recover(&FAILURE),
        y_now,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chat stays where the game puts it unless asked (#1740).
    #[test]
    fn the_chat_stays_put_by_default() {
        assert_eq!(DEFAULT, "0");
        assert_eq!(pixels_for(DEFAULT.parse().unwrap()), (0, false));
    }

    /// A reason is said once, in the console too.
    #[test]
    fn a_failure_is_said_in_the_console() {
        crate::own_process::in_own_process(
            "chat_position::tests::a_failure_is_said_in_the_console",
            || {
                let fail = || set_failure(Some("no call"));
                assert_eq!(
                    crate::fake_console::printed_by(fail),
                    format!("[DoD Studio] {NAME} not applied -- no call\n")
                );
                assert_eq!(crate::fake_console::printed_by(fail), "");
            },
        );
    }

    #[test]
    fn a_value_rounds_to_a_pixel_and_stops_at_the_limit() {
        assert_eq!(pixels_for(40.0), (40, false));
        assert_eq!(pixels_for(-40.0), (-40, false));
        assert_eq!(pixels_for(12.6), (13, false));
        assert_eq!(pixels_for(-12.4), (-12, false));
        assert_eq!(pixels_for(4096.0), (MAX_PIXELS, false));
        assert_eq!(pixels_for(5000.0), (MAX_PIXELS, true));
        assert_eq!(pixels_for(-5000.0), (-MAX_PIXELS, true));
        assert_eq!(pixels_for(f32::INFINITY), (MAX_PIXELS, true));
        assert_eq!(pixels_for(f32::NEG_INFINITY), (-MAX_PIXELS, true));
        assert_eq!(pixels_for(f32::NAN), (0, true));
    }

    /// Up is a smaller y on screen; a change moves the chat by the difference,
    /// and going back to 0 gives the game's own y back.
    #[test]
    fn the_stored_y_moves_by_the_difference() {
        let game = 600;
        let up_50 = shifted_y(game, 0, 50);
        assert_eq!(up_50, 550);
        let down_20 = shifted_y(up_50, 50, -20);
        assert_eq!(down_20, 620);
        assert_eq!(shifted_y(down_20, -20, 0), game);
        assert_eq!(shifted_y(game, 0, 0), game);
    }

    #[test]
    fn the_pattern_parses_and_indexes_the_call_and_the_y() {
        assert!(scan::Pattern::parse(PATTERN).is_ok());
        assert!(scan::Pattern::parse(&open_pattern()).is_ok());
        let tokens: Vec<&str> = PATTERN.split_whitespace().collect();
        assert_eq!(
            &tokens[CALL_AT - 2..CALL_AT],
            &["46", "10"],
            "after the flag write"
        );
        assert_eq!(tokens[CALL_AT], "E8");
        assert!(
            tokens[CALL_AT + 1..CALL_AT + CALL_LEN]
                .iter()
                .all(|t| *t != "??"),
            "the call's rel32 is pinned"
        );
        assert_eq!(
            &tokens[CALL_AT + CALL_LEN..Y_AT],
            &["5E", "A3"],
            "pop esi; mov [y], eax"
        );
        assert!(tokens[Y_AT..Y_AT + 4].iter().all(|t| *t == "??"));
        assert_eq!(
            &tokens[tokens.len() - 3..],
            &["C2", "1C", "00"],
            "the handler's ret 0x1c"
        );
    }

    #[test]
    fn the_open_pattern_leaves_only_the_call_open() {
        let open = open_pattern();
        let a: Vec<&str> = PATTERN.split_whitespace().collect();
        let b: Vec<&str> = open.split_whitespace().collect();
        assert_eq!(a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            if (CALL_AT..CALL_AT + CALL_LEN).contains(&i) {
                assert_eq!(*y, "??");
            } else {
                assert_eq!(x, y);
            }
        }
        assert_eq!(stock_call(), [0xe8, 0x64, 0xfb, 0xff, 0xff]);
    }

    /// As in the shipped client.dll: the call at +0x46137 goes to +0x45ca0.
    #[test]
    fn the_stock_call_goes_to_the_y_function() {
        let base = 0x0190_0000;
        assert_eq!(call_target(base + 0x46137, &stock_call()), base + 0x45ca0);
    }

    #[test]
    fn the_status_words_say_which_way() {
        assert_eq!(describe(0), "where the game puts it");
        assert_eq!(describe(30), "30 px higher");
        assert_eq!(describe(-30), "30 px lower");
    }

    const STOCK: [u8; CALL_LEN] = [0xe8, 0x64, 0xfb, 0xff, 0xff];
    const MINE: [u8; CALL_LEN] = [0xe8, 1, 2, 3, 4];
    const OTHER: [u8; CALL_LEN] = [0xe8, 9, 9, 9, 9];

    /// Another tool's live hook is never written over; a call of ours left
    /// by an earlier load (into memory that is no longer code) is.
    #[test]
    fn only_a_dead_call_is_written_over() {
        let never = || -> bool { panic!("asked about the stock call or ours") };
        assert_eq!(classify(STOCK, STOCK, MINE, never), Site::Stock);
        assert_eq!(classify(MINE, STOCK, MINE, never), Site::Ours);
        assert_eq!(
            classify([0x90; CALL_LEN], STOCK, MINE, never),
            Site::NotACall
        );
        assert_eq!(classify(OTHER, STOCK, MINE, || true), Site::Foreign);
        assert_eq!(classify(OTHER, STOCK, MINE, || false), Site::Leftover);
        assert!(step_for(Site::Foreign, 150).is_err());
        assert!(step_for(Site::Foreign, 0).is_err());
        assert!(step_for(Site::NotACall, 150).is_err());
        let leftover = step_for(Site::Leftover, 0).unwrap();
        assert_eq!(leftover.write, Some(false), "back to the stock call");
        assert!(leftover.forget_move);
    }

    /// A `client.dll` found with the stock call again while the cvar is
    /// unchanged gets ours back, and the move the old one's y carried is
    /// forgotten, so the next change doesn't shift a y nothing moved.
    #[test]
    fn a_call_found_stock_again_is_rewritten_and_the_old_shift_forgotten() {
        assert_eq!(
            step_for(Site::Stock, 150),
            Ok(Step {
                forget_move: true,
                live_now: false,
                write: Some(true)
            })
        );
        assert_eq!(
            step_for(Site::Stock, 0),
            Ok(Step {
                forget_move: true,
                live_now: false,
                write: None
            })
        );
    }

    /// With our function in the call, a new value is live at once, so the
    /// stored y moves now, even when writing the stock call back then fails.
    #[test]
    fn with_ours_in_place_the_value_is_live_before_any_write() {
        assert_eq!(
            step_for(Site::Ours, 0),
            Ok(Step {
                forget_move: false,
                live_now: true,
                write: Some(false)
            })
        );
        assert_eq!(
            step_for(Site::Ours, 150),
            Ok(Step {
                forget_move: false,
                live_now: true,
                write: None
            })
        );
    }

    #[test]
    fn the_status_says_where_or_why_not() {
        assert_eq!(
            status_text(150, 150, "", Some(403)),
            format!(
                "{NAME} = 150: the chat draws 150 px higher (first line at y 403, the game's own 553)"
            )
        );
        assert_eq!(
            status_text(0, 0, "", None),
            format!("{NAME} = 0: the chat draws where the game puts it")
        );
        let failed = status_text(150, 0, "could not find the chat's position call", Some(553));
        assert!(
            failed.starts_with(&format!("{NAME} = 150: not applied -- could not find")),
            "{failed}"
        );
    }

    /// Before the game's first chat message its stored y is still the 0 it
    /// starts at (shifted by any move), which the status must not give as a
    /// position (#2001).
    #[test]
    fn before_the_first_chat_message_the_status_says_not_drawn_yet() {
        assert_eq!(
            status_text(150, 150, "", Some(-150)),
            format!(
                "{NAME} = 150: the chat draws 150 px higher (not drawn yet: the game sets its y at the first chat message)"
            ),
            "before the first chat message the stored y is the game's 0 shifted by the move"
        );
        assert_eq!(
            status_text(0, 0, "", Some(0)),
            format!(
                "{NAME} = 0: the chat draws where the game puts it (not drawn yet: the game sets its y at the first chat message)"
            )
        );
    }

    /// The replacement and the patching, on i686 (CI's 32-bit job): our
    /// function gives the stock y moved by the setting (the in-game numbers),
    /// and `apply` writes the call ours, then stock, and leaves a non-call.
    #[cfg(target_arch = "x86")]
    #[test]
    fn the_replacement_moves_the_y_and_apply_swaps_the_call() {
        unsafe extern "thiscall" fn game_y(_this: *mut std::ffi::c_void) -> i32 {
            553
        }
        ORIGINAL.store(game_y as ChatYFn as usize, Ordering::Release);
        for (up, y) in [(150, 403), (-80, 633), (0, 553)] {
            MOVE_UP_PX.store(up, Ordering::Relaxed);
            assert_eq!(unsafe { moved_chat_y(std::ptr::null_mut()) }, y);
        }

        let mut site = vec![0u8; 16];
        let address = site.as_mut_ptr() as usize;
        let stock = call_bytes(address, ORIGINAL.load(Ordering::Acquire));
        let mine = call_bytes(address, ours_address().unwrap());
        site[..CALL_LEN].copy_from_slice(&stock);
        assert_eq!(apply(address, 150), Ok(true));
        assert_eq!(site[..CALL_LEN], mine);
        assert_eq!(MOVE_UP_PX.load(Ordering::Relaxed), 150);
        assert_eq!(apply(address, 150), Ok(false), "nothing to write twice");
        assert_eq!(apply(address, 0), Ok(true));
        assert_eq!(site[..CALL_LEN], stock);
        site[..CALL_LEN].copy_from_slice(&[0x90; CALL_LEN]);
        assert!(matches!(apply(address, 150), Err(Some(_))));
        assert_eq!(apply(address, 150), Err(None), "said once");
        assert_eq!(site[..CALL_LEN], [0x90; CALL_LEN]);
        REFUSED.store(0, Ordering::Relaxed);
        STORED_Y_MOVED_UP_PX.store(0, Ordering::Relaxed);
        MOVE_UP_PX.store(0, Ordering::Relaxed);
    }
}
