//! Keeps DoD's spectator panel from crashing the game when it asks for the
//! map's name and no map is loaded any more (#1965).
//!
//! ## The bug
//!
//! `TeamFortressViewport::UpdateSpectatorPanel` (`client.dll+0x7f7f0`) asks
//! the engine for the level's name (`pfnGetLevelName`) and hands it to the
//! client's `COM_FileBase` (`+0x22040`), which cuts `maps/` and `.bsp` off.
//! `COM_FileBase` never checks for an empty name: it looks for the dot
//! backwards from before the name's start. When a dot is what it meets there,
//! its length comes out below zero, and the C runtime's `strncpy`
//! (`+0x887c0`) then clears memory past the top of the stack:
//!
//! ```text
//! CRASH: access violation (0xc0000005) at client.dll+0x888a9
//! ```
//!
//! With no level the name is empty. The pre-Anniversary engine gives the same
//! empty string every time, so there it always crashes; what stands before
//! the 25th Anniversary engine's is not measured.
//!
//! Seen four times, all in capture batches on the pre-Anniversary build and
//! all through this function: a batch had begun its first seek in a demo, and
//! the hook's own line about a demo the engine stopped stands 36 to 39 ms
//! before the crash. So most likely the engine ended the demo, which leaves
//! no level, and the panel's next update crashed. The guard keeps the game
//! open; the demo is still over, and the batch goes on with the next. A
//! `spec_mode` typed with no map loaded crashed at the same address, most
//! likely the same way (`spec_mode_guard`).
//!
//! ## The fix
//!
//! The panel calls `COM_FileBase` through a table of pointers in
//! `client.dll`'s data ([`SLOT_RVA`]). [`install`] points that one entry at
//! [`file_base`], which answers an empty name with an empty base name and
//! hands every other to the game's own. No code is patched. Anything else
//! that calls through the entry gets the same answer. `COM_FileBase`'s only
//! direct callers are the jump in that entry and `HUD_IsGame`, which tests
//! for an empty name itself.
//!
//! `client.dll` is byte-identical in both movie installs, so one set of
//! addresses covers both. Everything read is checked first ([`check`]), and
//! `tools/verify_map_name_guard.py` checks the same against the files.
//! `GOLDSRC_HOOKS_MAP_NAME_GUARD=0` turns it off for a session.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the hooks are 32-bit only")
)]

use std::ffi::c_char;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::engine;

/// The table entry the spectator panel calls `COM_FileBase` through.
const SLOT_RVA: usize = 0xc_1af8;
/// What the entry holds: a jump to `COM_FileBase`.
const THUNK_RVA: usize = 0x2_03a0;
/// `COM_FileBase(const char *in, char *out)`, cdecl.
const FILE_BASE_RVA: usize = 0x2_2040;
/// `jmp rel32`.
const JMP: u8 = 0xe9;
const JMP_LEN: usize = 5;
/// `COM_FileBase`'s first instructions: `in` from the stack, its length, and
/// the first look for a dot, with no test for an empty name between them.
const FILE_BASE_BYTES: [u8; 32] = [
    0x56, 0x8b, 0x74, 0x24, 0x08, 0x57, 0x8b, 0xfe, 0x83, 0xc9, 0xff, 0x33, 0xc0, 0xf2, 0xae, 0xf7,
    0xd1, 0x83, 0xc1, 0xfe, 0x8b, 0xc1, 0x85, 0xc0, 0x74, 0x15, 0x8a, 0x14, 0x30, 0x80, 0xfa, 0x2e,
];

type FileBaseFn = unsafe extern "C" fn(*const c_char, *mut c_char);

/// Off with `GOLDSRC_HOOKS_MAP_NAME_GUARD=0`.
pub static ENABLED: AtomicBool = AtomicBool::new(true);
/// What the table entry held: the game's jump to `COM_FileBase`. 0 until
/// [`install`].
static REAL: AtomicUsize = AtomicUsize::new(0);
/// How many empty names [`file_base`] has answered.
static STOPPED: AtomicU32 = AtomicU32::new(0);
/// Lines [`file_base`] writes to the log before it only counts.
const LOG_LINES: u32 = 4;

/// Whether `image`, `client.dll` as loaded at `base`, holds the table entry,
/// the jump it points at and `COM_FileBase` where the analysed build does.
fn check(image: &[u8], base: usize) -> Result<(), String> {
    let bytes = |rva: usize, len: usize| {
        image
            .get(rva..rva + len)
            .ok_or_else(|| "client.dll is smaller than the analysed build".to_string())
    };
    let word = |rva: usize| bytes(rva, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if bytes(FILE_BASE_RVA, FILE_BASE_BYTES.len())? != FILE_BASE_BYTES {
        return Err(format!(
            "COM_FileBase (+{FILE_BASE_RVA:#x}) is not the analysed build's"
        ));
    }
    let target = (THUNK_RVA + JMP_LEN).wrapping_add_signed(word(THUNK_RVA + 1)? as i32 as isize);
    if bytes(THUNK_RVA, 1)? != [JMP] || target != FILE_BASE_RVA {
        return Err(format!(
            "+{THUNK_RVA:#x} is not the jump to COM_FileBase it is in the analysed build"
        ));
    }
    let held = word(SLOT_RVA)? as usize;
    if held != base + THUNK_RVA {
        return Err(format!(
            "the table entry at +{SLOT_RVA:#x} holds {held:#x}, not that jump"
        ));
    }
    Ok(())
}

/// Puts [`file_base`] in the panel's table entry. Called each time the client
/// starts, before any map loads; a copy that already has it is left alone.
pub fn install() {
    let Some(base) = engine::client_module_base() else {
        return;
    };
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe { crate::debug::report("map_name_guard: off (GOLDSRC_HOOKS_MAP_NAME_GUARD=0)") };
        return;
    }
    let said = match unsafe { install_at(base) } {
        Ok(()) => {
            "map_name_guard: installed (with no map loaded the spectator panel gets an empty map name, not a crash) (#1965)"
                .to_string()
        }
        Err(why) => format!(
            "map_name_guard: not installed -- {why}; the spectator panel can crash the game when a demo ends by itself (#1965)"
        ),
    };
    unsafe { crate::debug::report(&said) };
}

/// Safety: `base` must be a mapped `client.dll`.
unsafe fn install_at(base: usize) -> Result<(), String> {
    let ours = file_base as *const () as usize;
    {
        // Safety: as asked of the caller.
        let image = unsafe { crate::pe::mapped_image(base as *mut u8) }
            .ok_or_else(|| "client.dll has no readable PE header".to_string())?;
        // The base can't say whether this copy has it: client.dll opts out of
        // ASLR, so one loaded again usually lands at the same place.
        if REAL.load(Ordering::Acquire) != 0
            && image.get(SLOT_RVA..SLOT_RVA + 4) == Some(&(ours as u32).to_le_bytes())
        {
            return Ok(());
        }
        // The status line must not speak for an earlier copy.
        check(image, base).inspect_err(|_| REAL.store(0, Ordering::Release))?;
    }
    // Safety: `check` found the entry inside the image, holding the jump to
    // a function with `file_base`'s signature.
    unsafe { crate::patch::swap_vftable_slot(base + SLOT_RVA, ours, &REAL) }
}

/// The spectator panel's `COM_FileBase`.
///
/// Safety: called by the game with a name of its own, or null, and a buffer
/// to write to.
unsafe extern "C" fn file_base(name: *const c_char, out: *mut c_char) {
    // Safety: a string of the game's own when not null.
    let empty = name.is_null() || unsafe { *name } == 0;
    let real = REAL.load(Ordering::Acquire);
    if empty || real == 0 {
        if !out.is_null() {
            // Safety: the caller's buffer, which takes at least the ending 0.
            unsafe { *out = 0 };
        }
        if empty {
            stopped_one();
        }
        return;
    }
    // Safety: the game's own function, with the arguments it was given.
    unsafe {
        let real: FileBaseFn = std::mem::transmute::<usize, FileBaseFn>(real);
        real(name, out);
    }
}

fn stopped_one() {
    let count = STOPPED.fetch_add(1, Ordering::Relaxed) + 1;
    if count <= LOG_LINES {
        unsafe {
            crate::debug::report(&format!(
                "map_name_guard: the game asked for the map's name with no map loaded ({count} so far){} (#1965)",
                if count == LOG_LINES {
                    " (the rest are only counted)"
                } else {
                    ""
                }
            ))
        };
    }
}

/// The `ds_debug_status` line, or `None` when the guard isn't in.
pub fn status_line() -> Option<String> {
    (REAL.load(Ordering::Relaxed) != 0).then(|| {
        let stopped = STOPPED.load(Ordering::Relaxed);
        format!(
            "map name guard: {stopped} empty map name{} answered",
            if stopped == 1 { "" } else { "s" }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: usize = 0x0190_0000;

    /// An image that holds only what [`check`] and [`install_at`] read, as if
    /// loaded at `base`.
    fn image(base: usize) -> Vec<u8> {
        let mut image = vec![0u8; SLOT_RVA + 4];
        // The PE header `pe::image_size` reads.
        let nt = 0x80;
        image[0x3c..0x40].copy_from_slice(&(nt as u32).to_le_bytes());
        image[nt..nt + 4].copy_from_slice(b"PE\0\0");
        let size = (image.len() as u32).to_le_bytes();
        image[nt + 80..nt + 84].copy_from_slice(&size);
        image[FILE_BASE_RVA..FILE_BASE_RVA + FILE_BASE_BYTES.len()]
            .copy_from_slice(&FILE_BASE_BYTES);
        // The bytes in the file: `jmp +0x22040`.
        image[THUNK_RVA..THUNK_RVA + JMP_LEN].copy_from_slice(&[0xe9, 0x9b, 0x1c, 0x00, 0x00]);
        image[SLOT_RVA..].copy_from_slice(&((base + THUNK_RVA) as u32).to_le_bytes());
        image
    }

    #[test]
    fn only_the_analysed_client_is_accepted() {
        assert_eq!(check(&image(BASE), BASE), Ok(()));
        assert!(
            check(&image(BASE), BASE + 0x1_0000).is_err(),
            "another base"
        );
        for at in [FILE_BASE_RVA + 9, THUNK_RVA, THUNK_RVA + 1, SLOT_RVA] {
            let mut other = image(BASE);
            other[at] ^= 1;
            assert!(check(&other, BASE).is_err(), "+{at:#x} changed");
        }
        let mut short = image(BASE);
        short.pop();
        assert!(check(&short, BASE).is_err());
    }

    /// [`REAL`] is the process's, so the tests that set it take turns.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn slot_of(image: &[u8]) -> usize {
        let held = &image[SLOT_RVA..SLOT_RVA + 4];
        u32::from_le_bytes([held[0], held[1], held[2], held[3]]) as usize
    }

    #[cfg(target_arch = "x86")]
    #[test]
    fn installing_puts_our_function_in_the_panels_entry() {
        let _one = lock_recover::lock_or_recover(&ONE);
        let ours = file_base as *const () as usize;
        let mut client = image(0);
        let base = client.as_ptr() as usize;
        client[SLOT_RVA..].copy_from_slice(&((base + THUNK_RVA) as u32).to_le_bytes());
        // Safety: an image of this test's own, writable and large enough.
        unsafe {
            assert_eq!(install_at(base), Ok(()));
            assert_eq!(slot_of(&client), ours);
            assert_eq!(REAL.load(Ordering::Relaxed), base + THUNK_RVA);
            // Again on the same copy: `REAL` must not become our own function.
            assert_eq!(install_at(base), Ok(()));
            assert_eq!(REAL.load(Ordering::Relaxed), base + THUNK_RVA);
            // A copy loaded again at the same base holds the game's jump.
            client[SLOT_RVA..].copy_from_slice(&((base + THUNK_RVA) as u32).to_le_bytes());
            assert_eq!(install_at(base), Ok(()));
            assert_eq!(slot_of(&client), ours);
            // Another build is left alone.
            client[SLOT_RVA..].copy_from_slice(&((base + THUNK_RVA) as u32).to_le_bytes());
            client[FILE_BASE_RVA] ^= 1;
            assert!(install_at(base).is_err());
            assert_eq!(slot_of(&client), base + THUNK_RVA);
            assert_eq!(REAL.load(Ordering::Relaxed), 0, "nothing is guarded");
        }
    }

    /// A stand-in for the game's function: marks the buffer.
    unsafe extern "C" fn real(name: *const c_char, out: *mut c_char) {
        // Safety: the test's own string and buffer.
        unsafe { *out = *name };
    }

    #[test]
    fn an_empty_name_never_reaches_the_game() {
        let _one = lock_recover::lock_or_recover(&ONE);
        let map = c"maps/dod_anzio.bsp".as_ptr();
        let before = STOPPED.load(Ordering::Relaxed);
        let mut out = [b'x' as c_char; 4];
        // Safety: strings and a buffer of this test's.
        unsafe {
            file_base(map, out.as_mut_ptr());
            assert_eq!(
                out[0], 0,
                "nothing to hand it to: empty, not left as it was"
            );
            REAL.store(real as *const () as usize, Ordering::Release);
            out[0] = b'x' as c_char;
            file_base(c"".as_ptr(), out.as_mut_ptr());
            assert_eq!(out, [0, b'x' as c_char, b'x' as c_char, b'x' as c_char]);
            out[0] = b'x' as c_char;
            file_base(std::ptr::null(), out.as_mut_ptr());
            assert_eq!(out[0], 0);
            file_base(c"".as_ptr(), std::ptr::null_mut());
            assert_eq!(STOPPED.load(Ordering::Relaxed), before + 3);
            file_base(map, out.as_mut_ptr());
        }
        assert_eq!(out[0], b'm' as c_char, "a name goes to the game's own");
        assert_eq!(STOPPED.load(Ordering::Relaxed), before + 3);
        assert!(status_line().is_some_and(|line| line.contains("empty map name")));
        REAL.store(0, Ordering::Release);
    }
}
