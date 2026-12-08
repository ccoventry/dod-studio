//! A crash fix: text a demo carries that holds a `%` no longer crashes the
//! game while `developer` is on (#1851).
//!
//! ## The engine bug
//!
//! `viewdemo` loads a demo into HLTV's `Core.dll`, which prints some of what
//! the recording server sent through `hw.dll`'s system interface. A DoD
//! `TextMsg` goes through its `DPrintf` (slot 4, `+0x10`), as
//! `DPrintf("%s\n", text)`. `hw.dll`'s `SystemWrapper::DPrintf` formats that
//! into a static 8 KB buffer and then hands the buffer to `Con_DPrintf` **as
//! its format string**:
//!
//! ```text
//!     push <va_list>; push fmt; push 0x2000; push <buffer>
//!     call vsnprintf
//!     push <buffer>
//!     call Con_DPrintf        ; E8 rel32   <- call dprintf_text
//!     add  esp, ...           ; the caller pops every argument
//! ```
//!
//! So a `%s` inside the text reads whatever is on the stack. `Con_DPrintf`
//! returns at once while `developer` is 0, so the bug only shows with it on.
//! `solifotw-gaul1` has six `TextMsg`s reading `Unknown command: %s` (its
//! recorder's Anniversary-only cvars, refused by the server); the
//! 25th Anniversary build read `0x25` for that `%s` and died in `ucrtbase`,
//! the pre-Anniversary build found a readable pointer and printed
//! `Unknown command: Unknown command: %s` instead. `Printf` (slot 3) is not
//! affected: both builds pass its buffer as `Con_DPrintf("%s", buffer)`.
//!
//! ## The fix
//!
//! The call is pointed at [`dprintf_text`], which takes the same one argument,
//! cdecl, and calls the real `Con_DPrintf("%s", text)`: the text prints as
//! written, and nothing reads the stack. It is a crash fix that changes
//! neither the picture nor the sound, so it is always on, with no cvar; only
//! `GOLDSRC_HOOKS_HLTV_PRINT_FIX=0` leaves it out, for a diagnosis.
//!
//! | build | the call | `Con_DPrintf` |
//! | --- | --- | --- |
//! | pre-Anniversary | `hw.dll+0xb1dff` | `+0x2cc90` |
//! | 25th Anniversary | `+0x224daf` | `+0x1bb8c0` |
//!
//! The 2017 pre-Anniversary build (7561) is not mapped; its scan misses and the
//! module says so. `tools/verify_hltv_print_offsets.py` checks both builds:
//! the signature is unique, it is the function in slot 4 of the system
//! interface, the call goes to a function that reads `developer` and takes a
//! format and its arguments, and slot 3 already passes `"%s"`.

use std::ffi::c_char;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::hw_call_site::{Build, CALL_LEN, CallSite, call_bytes};

/// The whole of `SystemWrapper::DPrintf`, the buffer's address and the
/// `vsnprintf` call left open; only the patched call's `rel32` is pinned.
const BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        pattern: "55 8B EC 8B 4D 0C 8D 45 10 50 51 68 00 20 00 00 68 ?? ?? ?? ?? \
                  E8 ?? ?? ?? ?? 68 ?? ?? ?? ?? E8 8C AE F7 FF 83 C4 14 5D C3",
        at: 31,
    },
    Build {
        name: "25th Anniversary",
        pattern: "55 8B EC 8D 45 10 50 6A 00 FF 75 0C 68 00 20 00 00 68 ?? ?? ?? ?? \
                  E8 ?? ?? ?? ?? 8B 08 FF 70 04 83 C9 01 51 FF 15 ?? ?? ?? ?? \
                  68 ?? ?? ?? ?? E8 0C 6B F9 FF 83 C4 20 5D C3",
        at: 47,
    },
];

/// Off only for a diagnosis (`GOLDSRC_HOOKS_HLTV_PRINT_FIX=0`).
pub static ENABLED: AtomicBool = AtomicBool::new(true);

static SITE: CallSite = CallSite::new("SystemWrapper::DPrintf's call to Con_DPrintf", &BUILDS);

/// The real `Con_DPrintf`, read from the stock call.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Whether the call is ours.
static INSTALLED: AtomicBool = AtomicBool::new(false);

type ConDPrintfFn = unsafe extern "C" fn(format: *const c_char, ...);
type DPrintfTextFn = unsafe extern "C" fn(text: *const c_char);

/// What `SystemWrapper::DPrintf` calls instead of `Con_DPrintf(buffer)`: the
/// same one argument, cdecl, nothing returned.
unsafe extern "C" fn dprintf_text(text: *const c_char) {
    let original = ORIGINAL.load(Ordering::Acquire);
    if original == 0 || text.is_null() {
        return;
    }
    // Safety: the address the stock call went to, Con_DPrintf itself, which
    // takes a format and its arguments.
    let original = unsafe { std::mem::transmute::<usize, ConDPrintfFn>(original) };
    unsafe { original(c"%s".as_ptr(), text) };
}

/// Points the call at [`dprintf_text`]. Called once, from the engine thread at
/// `Initialize`, before any demo loads; `hw.dll` never reloads.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "hltv_print_fix: off (GOLDSRC_HOOKS_HLTV_PRINT_FIX=0) -- a demo's text holding a % can crash the game while developer is on (#1851)",
            )
        };
        return;
    }
    if INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let result = SITE.resolve().and_then(|address| {
        let original = SITE
            .original_target()
            .ok_or("the stock call's target was not read")?;
        ORIGINAL.store(original, Ordering::Release);
        let ours: [u8; CALL_LEN] = call_bytes(address, dprintf_text as DPrintfTextFn as usize);
        SITE.put(true, ours).map(|_| address)
    });
    let line = match result {
        Ok(address) => {
            INSTALLED.store(true, Ordering::Release);
            format!(
                "hltv_print_fix: HLTV's DPrintf prints its text as written ({} hw.dll, call at {address:#x}) (#1851)",
                SITE.build_name().unwrap_or("?")
            )
        }
        Err(why) => format!("hltv_print_fix: not installed -- {why}"),
    };
    unsafe { crate::debug::report(&line) };
}

/// The `ds_debug_status` line, or `None` when it was never installed.
pub fn status_line() -> Option<String> {
    INSTALLED.load(Ordering::Relaxed).then(|| {
        format!(
            "HLTV print crash fix: on ({} hw.dll)",
            SITE.build_name().unwrap_or("?")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_build_pins_the_call_to_con_dprintf() {
        crate::hw_call_site::check_builds(&BUILDS);
    }

    #[test]
    fn the_pinned_calls_go_where_the_table_says() {
        // From the doc table: (build, call RVA, Con_DPrintf RVA).
        for (build, call, target) in [(0, 0xb1dff, 0x2cc90), (1, 0x224daf, 0x1bb8c0)] {
            let tokens: Vec<u8> = BUILDS[build]
                .pattern
                .split_whitespace()
                .skip(BUILDS[build].at)
                .take(CALL_LEN)
                .map(|t| u8::from_str_radix(t, 16).unwrap())
                .collect();
            let bytes: [u8; CALL_LEN] = tokens.try_into().unwrap();
            assert_eq!(
                crate::hw_call_site::call_target(call, &bytes),
                target,
                "{}",
                BUILDS[build].name
            );
        }
    }
}
