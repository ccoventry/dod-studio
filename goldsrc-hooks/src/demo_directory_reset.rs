//! Lets `viewdemo` play a demo cut off before its end (#1983) after another
//! demo in the same session, not only as the session's first, and past a
//! second section mark at the end of its loading part (#2273).
//!
//! ## The bug
//!
//! `DemoFile::LoadDemo` in `Core.dll` (pre-Anniversary `+0x767c`, 25th
//! Anniversary `+0x4a23`) seeks to the header's directory offset and reads the
//! directory's entry count into the reader at `this+0xb68`, then the entries:
//!
//! ```text
//!   seek  file, [this+0x8e8]          ; the header's directory offset
//!   lea   esi, [this+0xb68]           ; the stolen bytes
//!   read  esi, 4, file                ; the entry count
//!   if 1 <= count <= 0x400: read the entries, start at entries[0].offset
//!   else: "WARNING! Demo had bogus number of directory entries!",
//!         mov dword ptr [esi], 2      ; two sections: loading and playback
//!         read straight on from the header
//! ```
//!
//! A file cut off before its end has no directory: the offset in its header
//! is past the end, the seek fails, the read reads nothing, and the count keeps
//! whatever the reader held before. `Core.dll` stays loaded between demos and
//! the reader is the same object, so after a whole demo it holds that demo's
//! count (2 for a POV recording): the count passes, the entries read nothing
//! either, and playback starts at an offset that isn't a frame
//! (`WARNING! DemoFile::ReadDemoPacket: message length > MAX_POSSIBLE_MSG`,
//! nothing loaded). As the session's first demo the reader is new and the
//! count 0, so the same file takes the "bogus" path and plays up to the cut.
//! Measured on PRE (2026-12-16): a cut POV demo loaded 0 packets as a batch's
//! second demo and 58,552 packets (680 s, up to the cut) as the first.
//!
//! ## The fix: a count that starts at 0
//!
//! One detour per build on the `lea`, which runs once per load, before the
//! read. The stub makes the same `lea`, then zeroes the count, so a read that
//! reads nothing leaves 0, the "bogus" path, exactly as on a fresh reader:
//!
//! ```asm
//!     lea  esi, [this+0xb68]          ; the stolen bytes
//!     mov  dword ptr [esi], 0
//!     jmp  dword ptr [RESUME]         ; the read's arguments
//! ```
//!
//! A demo with a directory reads its count over the 0, so nothing changes for
//! it. Only `[this+0xb68]` changes: neither instruction reads or writes a flag
//! or another register.
//!
//! ## The second section mark (#2273)
//!
//! On the "bogus" path `Core.dll` counts two sections, and every `NextSection`
//! frame read adds one: below the count it reads straight on, at the count it
//! ends the demo. One such frame closes the loading part of most demos. Some
//! have two there, right behind each other, so without a directory the second
//! ends the demo before its first playback frame: such a cut-off demo loaded
//! 58 packets of its loading part, with the hook and without it (measured on
//! PRE, 2026-12-29). A whole one's directory points past both.
//!
//! So the count written there becomes [`SECTIONS`], the most a directory may
//! have: one immediate, [`BOGUS_COUNT`] past the `lea`, checked byte for byte
//! before it is written. A demo with a directory never runs that instruction.
//! A cut-off demo then ends where its frames do, also one cut right after its
//! last `NextSection`, which used to end it. The hook's own readers of such a
//! demo go by the same count (`demo_file::sections`).
//!
//! Both are on by default with no cvar, as function fixes (CLAUDE.md, "Stock
//! look by default"): they change nothing a demo shows, only whether a cut-off
//! one loads at all. `GOLDSRC_HOOKS_DEMO_DIRECTORY_RESET=0` turns them off for
//! a session.
//!
//! ## When it installs
//!
//! `Core.dll` loads inside the first `viewdemo`, which reads the demo's
//! directory in that same command: too late for the section count of a cut-off
//! demo played first. So [`before_viewdemo`], which `demo_reload`'s wrapper of
//! the command calls, loads it from the game's folder a moment earlier and
//! patches it; the game's own load then finds it there. [`poll`] looks each
//! frame too, for a `viewdemo` that ran before the command was wrapped (one on
//! the launch line: its demo then plays as in the stock game) and for a `Core.dll`
//! that was loaded again.
//! Every engine build is patched, 7561 included (its `Core.dll` matches the
//! pre-Anniversary signature, at `+0x752c`):
//! `tools/verify_demo_directory_reset_offsets.py` checks all three.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// One `Core.dll` build's directory count read.
struct Build {
    name: &'static str,
    /// The loads of the file system and the file handle, the `lea`, and the
    /// read's arguments up to the call. Unique in that build's `Core.dll`.
    pattern: &'static str,
    /// Where the stolen bytes start within `pattern`.
    site: usize,
    /// `lea esi, [this+0xb68]`, `this` in that build's register.
    stolen: [u8; STOLEN_LEN],
    /// How far past the stolen bytes' start the "bogus" path writes its
    /// section count ([`BOGUS_COUNT`]).
    bogus_count: usize,
}

/// `lea esi, [reg+disp32]` is six bytes.
const STOLEN_LEN: usize = 6;
const _: () = assert!(STOLEN_LEN >= 5, "a jmp rel32 needs 5 bytes");

/// Where the reader keeps the directory's entry count. The stolen bytes
/// already hold it; the tests and `tools/verify_demo_directory_reset_offsets.py`
/// check them against it.
#[cfg(test)]
const COUNT_OFFSET: u32 = 0xb68;

/// The builds the fix knows, tried in order.
const BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        // mov ecx, [ebp+0xb84]; mov edx, [ebp+0x6c8]; the lea; push edx;
        // mov eax, [ecx]; push 4; push esi; call [eax+0x54]
        pattern: "8B 8D 84 0B 00 00 8B 95 C8 06 00 00 \
                  8D B5 68 0B 00 00 52 8B 01 6A 04 56 FF 50 54",
        site: 12,
        stolen: [0x8d, 0xb5, 0x68, 0x0b, 0x00, 0x00],
        bogus_count: 0x8e,
    },
    Build {
        name: "25th Anniversary",
        // mov ecx, [edi+0xb84]; the lea; push [edi+0x6c8]; push 4;
        // mov eax, [ecx]; push esi; call [eax+0x54]
        pattern: "8B 8F 84 0B 00 00 8D B7 68 0B 00 00 \
                  FF B7 C8 06 00 00 6A 04 8B 01 56 FF 50 54",
        site: 6,
        stolen: [0x8d, 0xb7, 0x68, 0x0b, 0x00, 0x00],
        bogus_count: 0x96,
    },
];

/// `mov dword ptr [esi], 2`: how many sections the "bogus" path counts to.
const BOGUS_COUNT: [u8; 6] = [0xc7, 0x06, 0x02, 0x00, 0x00, 0x00];
/// Where the number is in [`BOGUS_COUNT`].
const COUNT_IN_IT: usize = 2;
/// The sections it counts to instead: the most `Core.dll` takes from a
/// directory.
const SECTIONS: u32 = dem::demo_parser::MAX_DIRECTORY_ENTRIES;
const _: () = assert!(SECTIONS == 0x400, "the most Core.dll's own check takes");

/// Whether to install at all -- `GOLDSRC_HOOKS_DEMO_DIRECTORY_RESET=0` turns
/// it off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// Where the stub jumps back to: the instruction after the `lea`.
static RESUME: AtomicUsize = AtomicUsize::new(0);
/// The `Core.dll` the patch is in, and where its jump is; 0 when it isn't.
static PATCHED_BASE: AtomicUsize = AtomicUsize::new(0);
static PATCHED_AT: AtomicUsize = AtomicUsize::new(0);
/// The `Core.dll` the last failed install was on, so a failure is logged once.
static FAILED_BASE: AtomicUsize = AtomicUsize::new(0);
/// Set once the "off" line is logged.
static REPORTED_OFF: AtomicBool = AtomicBool::new(false);
static BUILD_NAME: Mutex<&str> = Mutex::new("");
/// Whether the last install raised the "bogus" path's section count too.
static COUNT_RAISED: AtomicBool = AtomicBool::new(false);

/// The stub, hand-assembled; see the module doc for the listing.
fn stub(build: &Build, resume_slot: usize) -> Vec<u8> {
    let mut code = build.stolen.to_vec();
    code.extend_from_slice(&[0xc7, 0x06, 0x00, 0x00, 0x00, 0x00]); // mov dword ptr [esi], 0
    code.extend_from_slice(&[0xff, 0x25]); // jmp dword ptr [abs32]
    code.extend_from_slice(&(resume_slot as u32).to_le_bytes());
    code
}

/// [`BOGUS_COUNT`] with [`SECTIONS`] in it.
fn raised_count() -> [u8; 6] {
    let mut code = BOGUS_COUNT;
    code[COUNT_IN_IT..].copy_from_slice(&SECTIONS.to_le_bytes());
    code
}

/// Makes the "bogus" path at `at` count to [`SECTIONS`] instead of 2.
///
/// # Safety
///
/// `at` is [`Build::bogus_count`] past a matched signature, in the function it
/// is in, and `Core.dll` isn't running it (the engine's thread is here).
unsafe fn raise_section_count(at: usize) -> Result<(), String> {
    // Safety: the caller's; six bytes of that function.
    let present = unsafe { std::slice::from_raw_parts(at as *const u8, BOGUS_COUNT.len()) };
    if present == raised_count() {
        // Put in before, and only the jump was lost since.
        return Ok(());
    }
    if present != BOGUS_COUNT {
        return Err(format!("expected {BOGUS_COUNT:02x?}, found {present:02x?}"));
    }
    // Safety: the number inside the instruction just checked.
    if unsafe { crate::patch::write_code_bytes(at + COUNT_IN_IT, &SECTIONS.to_le_bytes()) } {
        Ok(())
    } else {
        Err("the page could not be made writable".into())
    }
}

/// What [`install_at`] patched.
struct Installed {
    build: &'static str,
    /// The jump, and the stub it goes to.
    at: usize,
    stub: usize,
    /// Where the section count was raised, or why it wasn't.
    count: Result<usize, String>,
}

/// Finds the count read with the first of [`BUILDS`] whose signature
/// matches, and patches it and the "bogus" path's section count.
fn install_at(base: usize) -> Result<Installed, String> {
    let mut misses = Vec::new();
    for build in &BUILDS {
        // Safety: `base` is a module handle the loader gave us.
        let found = match unsafe { crate::scan::find_unique(base, build.pattern) } {
            Ok(found) => found,
            Err(why) => {
                misses.push(format!("{} signature: {why}", build.name));
                continue;
            }
        };
        let target = found + build.site;
        // Safety: inside the match, which is longer than site + stolen.
        let present = unsafe { std::slice::from_raw_parts(target as *const u8, STOLEN_LEN) };
        if present != build.stolen {
            return Err(format!(
                "expected {:02x?} at +{:#x}, found {present:02x?}",
                build.stolen,
                target - base
            ));
        }
        RESUME.store(target + STOLEN_LEN, Ordering::Release);
        let code = stub(build, RESUME.as_ptr() as usize);
        // Safety: the span was checked byte for byte above, and nothing
        // branches into it -- checked by
        // tools/verify_demo_directory_reset_offsets.py.
        let detour = unsafe { crate::detour::install(target, STOLEN_LEN, &code) }?;
        // Never undone (see `detour::Detour`): a `Core.dll` unloaded under it
        // takes the jump with it, and the stub page stays, unreachable.
        let count_at = target + build.bogus_count;
        // Safety: the "bogus" path of the function just matched, on the
        // engine's thread.
        let count = unsafe { raise_section_count(count_at) }
            .map(|()| count_at)
            .map_err(|why| format!("+{:#x}: {why}", count_at - base));
        return Ok(Installed {
            build: build.name,
            at: target,
            stub: detour.stub_address(),
            count,
        });
    }
    Err(misses.join("; "))
}

#[cfg(target_arch = "x86")]
fn core_dll() -> usize {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
    // Safety: a plain lookup of a loaded module by name.
    unsafe { GetModuleHandleA(c"Core.dll".as_ptr() as *const u8) as usize }
}

#[cfg(not(target_arch = "x86"))]
fn core_dll() -> usize {
    0
}

/// Loads the game's own `Core.dll`, as the `viewdemo` about to run does. It
/// stays loaded, as it does in the stock game once a demo has played.
#[cfg(target_arch = "x86")]
fn load_core_dll() {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let path = crate::game_folder::game_root().join("Core.dll");
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Safety: a NUL-terminated path that lives through the call. A file that
    // isn't there loads nothing, and `poll` patches whichever the game loads.
    unsafe { LoadLibraryW(wide.as_ptr()) };
}

#[cfg(not(target_arch = "x86"))]
fn load_core_dll() {}

/// Has the patches in before a named `viewdemo` reads its demo; the engine's thread,
/// right before the game's own command.
pub fn before_viewdemo() {
    if ENABLED.load(Ordering::Relaxed) && core_dll() == 0 {
        load_core_dll();
    }
    poll();
}

/// Installs the patches when `Core.dll` is loaded and doesn't have them. Runs
/// every frame from `commands::poll`: a module lookup, and a one-byte read
/// once the patch is in.
pub fn poll() {
    if !ENABLED.load(Ordering::Relaxed) {
        if !REPORTED_OFF.swap(true, Ordering::Relaxed) {
            unsafe {
                crate::debug::report(
                    "demo_directory_reset: off (GOLDSRC_HOOKS_DEMO_DIRECTORY_RESET=0) -- a demo cut off before its end loads nothing after another demo (#1983), or ends at its start when it has two section marks in a row there (#2273)",
                )
            };
        }
        return;
    }
    let base = core_dll();
    if base == 0 {
        PATCHED_BASE.store(0, Ordering::Relaxed);
        return;
    }
    if PATCHED_BASE.load(Ordering::Relaxed) == base {
        let at = PATCHED_AT.load(Ordering::Relaxed);
        // Safety: `at` is inside the module just found loaded at `base`.
        if unsafe { *(at as *const u8) } == 0xe9 {
            return;
        }
    }
    if FAILED_BASE.load(Ordering::Relaxed) == base {
        return;
    }
    match install_at(base) {
        Ok(Installed {
            build,
            at,
            stub,
            count,
        }) => {
            COUNT_RAISED.store(count.is_ok(), Ordering::Relaxed);
            let count = match count {
                Ok(count_at) => format!(
                    "a demo without a directory counts to {SECTIONS} sections at +{:#x} (#2273)",
                    count_at - base
                ),
                Err(why) => format!(
                    "the section count is not raised -- {why}; a cut-off demo with two section marks in a row at its start ends there (#2273)"
                ),
            };
            PATCHED_BASE.store(base, Ordering::Relaxed);
            PATCHED_AT.store(at, Ordering::Relaxed);
            if let Ok(mut name) = BUILD_NAME.lock() {
                *name = build;
            }
            unsafe {
                crate::debug::report(&format!(
                    "demo_directory_reset: installed ({build} Core.dll, DemoFile::LoadDemo's directory count starts at 0 at +{:#x}, stub {stub:#x}) (#1983); {count}",
                    at - base
                ))
            };
        }
        Err(why) => {
            FAILED_BASE.store(base, Ordering::Relaxed);
            unsafe {
                crate::debug::report(&format!(
                    "demo_directory_reset: not installed -- {why}; a demo cut off before its end loads nothing after another demo (#1983), or ends at its start when it has two section marks in a row there (#2273)"
                ))
            };
        }
    }
}

/// The `ds_debug_status` line, or `None` while `Core.dll` isn't patched.
pub fn status_line() -> Option<String> {
    if PATCHED_BASE.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let build = BUILD_NAME.lock().map(|name| *name).unwrap_or_default();
    let marks = if COUNT_RAISED.load(Ordering::Relaxed) {
        ""
    } else {
        ", but one with two section marks in a row at its start ends there"
    };
    Some(format!(
        "demo directory reset: on ({build} Core.dll), a cut-off demo loads after another{marks}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_assembles_to_what_the_module_doc_claims() {
        #[rustfmt::skip]
        let pre = vec![
            0x8d, 0xb5, 0x68, 0x0b, 0x00, 0x00, // lea  esi, [ebp+0xb68]
            0xc7, 0x06, 0x00, 0x00, 0x00, 0x00, // mov  dword ptr [esi], 0
            0xff, 0x25, 0x11, 0x11, 0x11, 0x11, // jmp  dword [RESUME]
        ];
        assert_eq!(stub(&BUILDS[0], 0x1111_1111), pre);
        let post = stub(&BUILDS[1], 0x1111_1111);
        assert_eq!(&post[..STOLEN_LEN], &BUILDS[1].stolen);
        assert_eq!(&post[STOLEN_LEN..], &pre[STOLEN_LEN..]);
    }

    #[test]
    fn each_build_steals_what_its_pattern_holds() {
        for build in &BUILDS {
            let bytes: Vec<Option<u8>> = build
                .pattern
                .split_whitespace()
                .map(|t| u8::from_str_radix(t, 16).ok())
                .collect();
            let stolen: Vec<Option<u8>> = build.stolen.iter().copied().map(Some).collect();
            assert_eq!(
                &bytes[build.site..build.site + STOLEN_LEN],
                &stolen[..],
                "{}",
                build.name
            );
            assert!(crate::scan::Pattern::parse(build.pattern).is_ok());
        }
    }

    /// The bytes [`raise_section_count`] leaves are the same instruction with
    /// the biggest count a directory may have.
    #[test]
    fn the_raised_count_is_the_most_a_directory_may_have() {
        let mut code = BOGUS_COUNT.to_vec();
        // Safety: this test's own bytes.
        unsafe { raise_section_count(code.as_mut_ptr() as usize) }.unwrap();
        assert_eq!(code, [0xc7, 0x06, 0x00, 0x04, 0x00, 0x00]); // mov dword ptr [esi], 0x400
        // Asked again, once only the jump beside it was lost.
        // Safety: as above.
        unsafe { raise_section_count(code.as_mut_ptr() as usize) }.unwrap();
        assert_eq!(code, raised_count());
    }

    #[test]
    fn a_count_that_isnt_the_known_one_is_left_alone() {
        let mut code = vec![0xc7, 0x06, 0x03, 0x00, 0x00, 0x00];
        let before = code.clone();
        // Safety: this test's own bytes.
        let why = unsafe { raise_section_count(code.as_mut_ptr() as usize) }.unwrap_err();
        assert!(why.contains("expected"), "{why}");
        assert_eq!(code, before);
    }

    /// The stolen `lea` puts the count's address in `esi` (the register the
    /// stub zeroes through) from `this+0xb68`, with a 32-bit displacement.
    #[test]
    fn the_lea_loads_the_count_address_into_esi() {
        for build in &BUILDS {
            assert_eq!(build.stolen[0], 0x8d, "lea: {}", build.name);
            let modrm = build.stolen[1];
            assert_eq!(modrm >> 6, 0b10, "disp32: {}", build.name);
            assert_eq!((modrm >> 3) & 7, 6, "esi: {}", build.name);
            assert_ne!(modrm & 7, 4, "no SIB byte: {}", build.name);
            assert_eq!(
                build.stolen[2..],
                COUNT_OFFSET.to_le_bytes(),
                "{}",
                build.name
            );
        }
    }
}
