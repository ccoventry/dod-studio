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
//! `+0x45ca0` takes no stack arguments and ends in a plain `ret`: the screen
//! height (or the top of the spectator bar while it shows) minus 5.5 line
//! heights, the same however many lines are showing. The drawer the chat
//! hands its lines to takes x and y as arguments (the chat passes x = 10),
//! so moving the chat moves nothing else drawn through it (#266, the
//! 2026-10-12 comment).
//!
//! ## The patch
//!
//! While the cvar is not 0, the call goes to [`moved_chat_y`], which calls
//! the stock function and subtracts the setting. At 0 the stock call is
//! written back, and a game that never asks for anything but 0 is never
//! written to. Since the y is only worked out when a message arrives, a
//! change also shifts the stored y by the difference, so a chat already on
//! screen moves on the next frame rather than at the next message.
//!
//! `client.dll` is one file, byte-identical in every install, so one pattern
//! covers both engine builds. It pins the call's `rel32` (relative within the
//! module, so not relocated) and the stored y's `mov [imm32], eax` after it.
//! `tools/verify_chat_position_offsets.py` checks the pattern, that the
//! callee ends in a plain `ret` and reads the line height, that the stored
//! y has no other writer and that `Draw` reads it, and that nothing branches
//! into the call.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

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
/// What [`moved_chat_y`] subtracts from the game's y.
static MOVE_UP: AtomicI32 = AtomicI32::new(0);
/// How far up the stored y has been moved, so a change shifts it by the
/// difference.
static IN_Y: AtomicI32 = AtomicI32::new(0);
/// Set the first time the cvar is not 0, so a session that never asks for
/// it never scans.
static TOUCHED: AtomicBool = AtomicBool::new(false);
/// Whether a failure has been reported, so it is said once.
static COMPLAINED: AtomicBool = AtomicBool::new(false);
/// The last cvar value acted on, as f32 bits; NaN until then.
static SEEN: AtomicI32 = AtomicI32::new(0x7fc0_0000);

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
fn resolve(base: usize) -> Result<usize, String> {
    if BASE.load(Ordering::Acquire) == base {
        let cached = ADDRESS.load(Ordering::Acquire);
        if cached != 0 {
            return Ok(cached);
        }
    }
    if FAILED_BASE.load(Ordering::Acquire) == base {
        return Err("the chat's position call was not found in this client.dll".into());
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
    Ok(address)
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
    y.wrapping_sub(MOVE_UP.load(Ordering::Relaxed))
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

/// Puts the call in the wanted state, returning whether anything was written.
fn apply(address: usize, moved: bool) -> Result<bool, String> {
    let ours = ours_address().ok_or("only the 32-bit build patches the game")?;
    let stock = call_bytes(address, ORIGINAL.load(Ordering::Acquire));
    let mine = call_bytes(address, ours);
    let want = if moved { mine } else { stock };
    // Safety: `resolve` proved the span is mapped code.
    let present: [u8; CALL_LEN] = unsafe { *(address as *const [u8; CALL_LEN]) };
    if present == want {
        return Ok(false);
    }
    // Anything but a call means something else patched it. A call to
    // neither target is one an earlier load of this DLL left: that address
    // is gone, so it is overwritten.
    if present != stock && present != mine && present[0] != 0xe8 {
        return Err(format!(
            "the chat's position call holds {present:02x?}, not a call -- something else has patched it"
        ));
    }
    // Safety: as above; written from the game's own thread between frames.
    if !unsafe { crate::patch::write_code_bytes(address, &want) } {
        return Err("could not make the chat's position call writable".into());
    }
    Ok(true)
}

/// Moves the chat already on screen from where it was put to `want`.
fn shift_stored_y(want: i32) {
    let had = IN_Y.swap(want, Ordering::Relaxed);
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

/// Follows `ds_hud_chat_move_up`. Called every frame from `commands::poll`.
pub fn poll() {
    let Some(raw) = CVAR.value() else {
        return;
    };
    let bits = raw.to_bits() as i32;
    if SEEN.load(Ordering::Relaxed) == bits && !COMPLAINED.load(Ordering::Relaxed) {
        return;
    }
    let (want, clamped) = pixels_for(raw);
    if want != 0 {
        TOUCHED.store(true, Ordering::Relaxed);
    } else if !TOUCHED.load(Ordering::Relaxed) {
        SEEN.store(bits, Ordering::Relaxed);
        return;
    }
    let Some(base) = engine::client_module_base() else {
        return;
    };
    let result = resolve(base).and_then(|address| {
        MOVE_UP.store(want, Ordering::Relaxed);
        apply(address, want != 0)
    });
    SEEN.store(bits, Ordering::Relaxed);
    match result {
        Ok(_) => {
            COMPLAINED.store(false, Ordering::Relaxed);
            shift_stored_y(want);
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
        Err(why) => {
            if !COMPLAINED.swap(true, Ordering::Relaxed) {
                unsafe {
                    crate::debug::report(&format!("chat_position: not applied yet -- {why}"))
                };
            }
        }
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

/// One line for `ds_debug_status`, once the cvar has been set, with the y the
/// chat's first line starts at now (the game's own is that plus the move):
/// HLAE's frames leave out the chat, so the number is what a test can read.
pub fn status_line() -> Option<String> {
    if !TOUCHED.load(Ordering::Relaxed) {
        return None;
    }
    let up = IN_Y.load(Ordering::Relaxed);
    let y = Y_ADDRESS.load(Ordering::Acquire) as *const i32;
    let at = if y.is_null() {
        String::new()
    } else {
        // Safety: `resolve` checked it is an aligned dword inside client.dll;
        // status runs on the engine's thread, the one that writes it.
        let now = unsafe { y.read() };
        format!(
            " (first line at y {now}, the game's own {})",
            now.wrapping_add(up)
        )
    };
    Some(format!(
        "{NAME} = {up}: the chat draws {}{at}",
        describe(up)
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
}
