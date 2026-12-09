//! DoD's auto-help hint panel, the boxed tip with a soldier's head in the
//! top-left corner that a POV demo shows wherever the recording player had
//! `_ah 1` (#286). `ds_hud_hints_follow_ah 1` lets the viewer's own `_ah`
//! decide whether it opens in demo playback, as it does in live play
//! (#1819). Off by default: a demo shows its hints as recorded, as stock.
//!
//! ## Why the game ignores `_ah` in a demo
//!
//! `client.dll` registers `_ah` and never reads it: one store of its
//! `cvar_t*` (`gHUD+0x6e2a8`), no load, no lookup by name. It only rides in
//! userinfo to the server, which decides whether to send a hint. The hint
//! then reaches the client as a `HudText` user message whose flag byte
//! (after the text) is nonzero, and that message is in the demo. So in stock
//! playback the viewer's `_ah` has no say, and `_ah 0` still shows every
//! hint the recorder got.
//!
//! ## What opens the panel
//!
//! ```text
//! CHudMessage::MsgFunc_HudText        +0x25470
//!     flag > 0 and gViewPortInterface: gViewPortInterface->ShowHintMessage(text)
//! DoDViewport::ShowHintMessage(text)          +0x1f8c0   __thiscall, one argument
//!     CHintPanel::ShowHintMessage(team, text) +0x207b0   text, team image, a timer
//!                                                        of 0.05 s per character
//!     tail-jumps to SetVisible(true)  [vtbl+0x74], which ends `ret 4`
//! ```
//!
//! Nothing else opens it, and the panel closes itself when its timer runs
//! out. A `HudText` with no flag byte is an ordinary HUD message and goes
//! another way, so map text and DoD's prompts are not touched.
//!
//! ## The patch
//!
//! While `ds_hud_hints_follow_ah` is on, a demo plays and the viewer's `_ah`
//! is `0`, `ret 4` (`C2 04 00`)
//! over `ShowHintMessage`'s first three bytes: the hint is dropped and its
//! one argument comes off the stack as the tail-jump's `ret 4` would have
//! taken it. The first instruction is `mov eax, [team global]`, whose
//! operand is an absolute address that moves with the load base, so the
//! stock bytes are read at the scan and written back otherwise, the way
//! `spectator_text.rs` keeps its own.
//!
//! With the cvar at `0` (its default) `_ah` is never read and the function
//! is left alone, so a demo shows its hints as stock playback does: a stock
//! cvar is not a fix's switch (CLAUDE.md, "Stock look by default"). `_ah 1`,
//! the game's default, leaves it alone too. Live play is never patched: the
//! server already obeys `_ah` there.
//!
//! Like `crosshair.rs`, the decision comes from the bytes every frame: a
//! re-loaded `client.dll` is patched again. Hiding after hints could show
//! (`_ah` set to 0 or the cvar turned on mid-demo, or a demo starting) also
//! closes a hint already
//! up (only from the engine's own thread) (`SetVisible(false)` on the
//! viewport's hint panel, the slot `ShowHintMessage` itself shows it
//! through): its own timer can leave it up for many seconds after a seek.
//!
//! `client.dll` is one file, identical in every install, so one pattern
//! covers both engine builds. `tools/verify_hint_panel_offsets.py` checks it
//! against a real `client.dll`: one match, that it is the function
//! `MsgFunc_HudText` calls through the viewport, the `ret 4` it ends in, and
//! that nothing branches into the three bytes.
//!
//! The machine gun's "Deploy your machine gun to Reload!" prompt has its own
//! setting, `ds_hud_hide_mg_hint` (`mg_reload_hint.rs`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::engine::{self};
use crate::names::console_name;
use crate::scan;
use crate::setting::Cvar;

pub const NAME: &str = console_name!("hud_hints_follow_ah");

/// Off by default: a demo shows the hints it recorded, as stock playback
/// does, whatever the viewer's `_ah` (CLAUDE.md, "Stock look by default").
pub const DEFAULT: &str = "0";

/// `ds_hud_hints_follow_ah`.
pub static CVAR: Cvar = Cvar::new();

/// The game's own auto-help cvar, registered by `client.dll` (default `1`).
const AH_NAME: &std::ffi::CStr = c"_ah";

/// `DoDViewport::ShowHintMessage`, whole: from its first instruction
/// (`mov eax, [abs]`) through the team check, the `CHintPanel::ShowHintMessage` call on
/// `[this+0x14]` (the hint panel) and the tail-jump to its `SetVisible`
/// (`[vtbl+0x74]`), so the two offsets [`close_open_hint`] uses are pinned.
const PATTERN: &str = "A1 ?? ?? ?? ?? 56 83 F8 01 8B F1 75 0C 8A 0D ?? ?? ?? ?? 84 C9 74 02 33 C0 \
                       8B 4C 24 08 51 8B 4E 14 50 E8 ?? ?? ?? ?? 8B 4E 14 5E \
                       C7 44 24 04 01 00 00 00 8B 11 FF 62 74";

/// `ret 4`, over the start of the function.
const HIDDEN: [u8; 3] = [0xc2, 0x04, 0x00];

/// `MsgFunc_HudText`'s flagged branch: `mov ecx, [gViewPortInterface]; test
/// ecx, ecx; je; mov edx, [ecx]; push edi; call [edx+0x14]` (`ShowHintMessage`).
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only 32-bit `close_open_hint` reads it")
)]
const VIEWPORT_CALL: &str = "8B 0D ?? ?? ?? ?? 85 C9 74 08 8B 11 57 FF 52 14";
/// Where `gViewPortInterface`'s address sits in [`VIEWPORT_CALL`].
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only 32-bit `close_open_hint` reads it")
)]
const VIEWPORT_AT: usize = 2;
/// The hint panel's pointer in the object `ShowHintMessage` runs on.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only 32-bit `close_open_hint` reads it")
)]
const HINT_PANEL_OFFSET: usize = 0x14;
/// `Panel::SetVisible(bool)`, the slot `ShowHintMessage` tail-jumps through.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only 32-bit `close_open_hint` reads it")
)]
const SET_VISIBLE_SLOT: usize = 0x74 / 4;

/// `_ah`, found by name once `client.dll` has registered it.
static AH: Cvar = Cvar::new();
/// `ShowHintMessage`'s address, 0 before a successful scan.
static ADDRESS: AtomicUsize = AtomicUsize::new(0);
/// The module base [`ADDRESS`] belongs to.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// A base the scan already failed on, so it isn't repeated every frame.
static FAILED_BASE: AtomicUsize = AtomicUsize::new(0);
/// The three stock bytes, little-endian.
static STOCK: AtomicU32 = AtomicU32::new(0);
/// Set the first time hints are to be hidden, so a session that never
/// needs it never scans.
static TOUCHED: AtomicBool = AtomicBool::new(false);
/// Whether hints are blocked right now.
static HIDDEN_NOW: AtomicBool = AtomicBool::new(false);
/// Whether a failure has been reported, so it is said once.
static COMPLAINED: AtomicBool = AtomicBool::new(false);
/// Set while hints could open (the stub was off), so switching on closes a
/// hint on screen only when there can be one.
static COULD_SHOW: AtomicBool = AtomicBool::new(false);

fn pack(bytes: [u8; 3]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
}

fn unpack(packed: u32) -> [u8; 3] {
    let b = packed.to_le_bytes();
    [b[0], b[1], b[2]]
}

/// [`PATTERN`] as it reads with [`HIDDEN`] over its first three bytes.
fn stubbed_pattern() -> String {
    format!("C2 04 00{}", &PATTERN["A1 ?? ??".len()..])
}

/// `ShowHintMessage`'s address in the module at `base`, scanning once per module.
fn resolve(base: usize) -> Result<usize, String> {
    if BASE.load(Ordering::Acquire) == base {
        let cached = ADDRESS.load(Ordering::Acquire);
        if cached != 0 {
            return Ok(cached);
        }
    }
    if FAILED_BASE.load(Ordering::Acquire) == base {
        return Err("DoDViewport::ShowHintMessage was not found in this client.dll".into());
    }
    // Safety: `client_module_base` only returns a base for a mapped module,
    // and it stays mapped for the session. The pattern starts with the stock
    // `A1`, so a function already stubbed never matches.
    let address = match unsafe { scan::find_unique(base, PATTERN) } {
        Ok(found) => found,
        Err(why) => {
            FAILED_BASE.store(base, Ordering::Release);
            // The stub over the start hides the stock `A1`; its first two
            // operand bytes are gone, so there is nothing to restore from.
            let stubbed = stubbed_pattern();
            if unsafe { scan::find_unique(base, &stubbed) }.is_ok() {
                return Err(
                    "DoDViewport::ShowHintMessage is already stubbed (C2 04 00) by an earlier load; \
                     restart the game to get hints back"
                        .into(),
                );
            }
            return Err(format!(
                "could not find DoDViewport::ShowHintMessage -- {why}"
            ));
        }
    };
    // Safety: the pattern matched, so these bytes are mapped code.
    let present = unsafe { *(address as *const [u8; 3]) };
    STOCK.store(pack(present), Ordering::Release);
    ADDRESS.store(address, Ordering::Release);
    BASE.store(base, Ordering::Release);
    Ok(address)
}

/// Puts `ShowHintMessage` in the wanted state, returning whether anything was
/// written.
fn apply(base: usize, hidden: bool) -> Result<bool, String> {
    let address = resolve(base)?;
    let stock = unpack(STOCK.load(Ordering::Acquire));
    let want = if hidden { HIDDEN } else { stock };
    // Safety: `resolve` proved the span is mapped code.
    let present = unsafe { *(address as *const [u8; 3]) };
    if present == want {
        return Ok(false);
    }
    if present != stock && present != HIDDEN {
        return Err(format!(
            "DoDViewport::ShowHintMessage starts {present:02x?}, neither the stock {stock:02x?} nor {HIDDEN:02x?} -- something else has patched it"
        ));
    }
    if !unsafe { crate::patch::write_code_bytes(address, &want) } {
        return Err("could not make DoDViewport::ShowHintMessage writable".into());
    }
    Ok(true)
}

/// Closes a hint already on screen, so turning the cvar on doesn't leave the
/// last one up: its own timer can run several seconds, longer after a seek.
/// Only called right after the stub went in, so no new hint can follow.
#[cfg(not(target_arch = "x86"))]
fn close_open_hint(_base: usize) -> Result<bool, String> {
    Err("only the 32-bit build draws hints".into())
}

#[cfg(target_arch = "x86")]
fn close_open_hint(base: usize) -> Result<bool, String> {
    // Safety: a mapped module; scanned once per switch-on, not per frame.
    let call = unsafe { scan::find_unique(base, VIEWPORT_CALL) }
        .map_err(|why| format!("could not find gViewPortInterface -- {why}"))?;
    unsafe {
        let global = (call as *const u8)
            .add(VIEWPORT_AT)
            .cast::<usize>()
            .read_unaligned();
        let viewport = (global as *const *const u8).read_unaligned();
        if viewport.is_null() {
            return Ok(false);
        }
        let panel = viewport
            .add(HINT_PANEL_OFFSET)
            .cast::<*mut std::ffi::c_void>()
            .read_unaligned();
        if panel.is_null() {
            return Ok(false);
        }
        let vftable = *(panel as *const *const usize);
        let set_visible: unsafe extern "thiscall" fn(*mut std::ffi::c_void, u32) =
            std::mem::transmute(*vftable.add(SET_VISIBLE_SLOT));
        set_visible(panel, 0);
    }
    Ok(true)
}

/// Whether the hint panel is kept shut: only with `ds_hud_hints_follow_ah`
/// on, while a demo plays, when the viewer's `_ah` is `0`. `_ah` not
/// registered (yet) leaves it alone. The lookups are closures so `_ah` is
/// never read with the cvar off or outside a demo, and demo playback is not
/// asked about with the cvar off.
fn hide_hints(
    follow_ah: bool,
    playing_demo: impl FnOnce() -> bool,
    ah: impl FnOnce() -> Option<f32>,
) -> bool {
    follow_ah && playing_demo() && ah() == Some(0.0)
}

fn playing_demo() -> bool {
    let Some(engfuncs) = engine::engfuncs() else {
        return false;
    };
    let api = engfuncs.p_demo_api;
    // Safety: the engine's own demo API table, for the session.
    !api.is_null() && unsafe { ((*api).is_playingback)() } != 0
}

/// `_ah`'s value, looking the cvar up until `client.dll` has registered it.
fn ah() -> Option<f32> {
    if AH.ptr().is_null() {
        let engfuncs = engine::engfuncs()?;
        // Safety: the engine's own cvar lookup, with a NUL-terminated name;
        // the cvar it returns lives for the session.
        let cvar = unsafe { (engfuncs.pfn_get_cvar_pointer)(AH_NAME.as_ptr()) };
        if cvar.is_null() {
            return None;
        }
        AH.set(cvar);
    }
    AH.value()
}

/// Follows `ds_hud_hints_follow_ah`, demo playback and `_ah`. Called every
/// frame from `commands::poll`.
pub fn poll() {
    // `_ah` is only looked up with the cvar on, while a demo plays: off, and
    // in live play, it has no say here.
    let wanted = hide_hints(CVAR.on(), playing_demo, ah);
    if wanted {
        TOUCHED.store(true, Ordering::Relaxed);
    } else {
        // Off (never stubbed, or put back below): a hint may open.
        COULD_SHOW.store(true, Ordering::Relaxed);
        if !TOUCHED.load(Ordering::Relaxed) {
            return;
        }
    }
    let Some(base) = engine::client_module_base() else {
        return;
    };
    match apply(base, wanted) {
        Ok(wrote) => {
            COMPLAINED.store(false, Ordering::Relaxed);
            HIDDEN_NOW.store(wanted, Ordering::Relaxed);
            // Only hiding after hints could open has one to close, and VGUI
            // is only called from the engine's own thread.
            let close = wrote
                && wanted
                && COULD_SHOW.swap(false, Ordering::Relaxed)
                && engine::hud_frame_driving();
            if wrote {
                let closed = match close.then(|| close_open_hint(base)) {
                    Some(Err(why)) => format!("; a hint on screen stays up: {why}"),
                    _ => String::new(),
                };
                unsafe {
                    crate::debug::report(&format!(
                        "hint_panel: {}{closed}",
                        if wanted {
                            "ds_hud_hints_follow_ah 1, demo playback with _ah 0 -- auto-help hints hidden"
                        } else {
                            "auto-help hints show again (follow off, _ah 1 or no demo)"
                        }
                    ))
                };
            }
        }
        Err(why) => {
            HIDDEN_NOW.store(false, Ordering::Relaxed);
            if wanted && !COMPLAINED.swap(true, Ordering::Relaxed) {
                unsafe {
                    crate::debug::report(&format!(
                        "hint_panel: ds_hud_hints_follow_ah 1, demo playback with _ah 0, but the hints can't be hidden yet -- {why}"
                    ))
                };
            }
        }
    }
}

/// One line for `ds_debug_status`, once hints have been hidden.
pub fn status_line() -> Option<String> {
    if !TOUCHED.load(Ordering::Relaxed) {
        return None;
    }
    Some(if HIDDEN_NOW.load(Ordering::Relaxed) {
        "auto-help hints: hidden (ds_hud_hints_follow_ah 1, demo playback with _ah 0; DoDViewport::ShowHintMessage is stubbed)"
            .to_string()
    } else {
        "auto-help hints: show (ds_hud_hints_follow_ah 0, _ah 1, or no demo playing)".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only demo playback with `_ah 0` hides hints, and only with
    /// `ds_hud_hints_follow_ah` on (#1819): `_ah 1` (the game's default)
    /// shows them as stock, live play is the server's call, and an `_ah` not
    /// registered yet changes nothing.
    #[test]
    fn hints_hide_only_in_a_demo_with_ah_0() {
        let hide = |playing: bool, ah: Option<f32>| hide_hints(true, || playing, || ah);
        assert!(hide(true, Some(0.0)));
        assert!(!hide(true, Some(1.0)));
        assert!(!hide(true, None));
        assert!(!hide(false, Some(0.0)));
        assert!(!hide(false, Some(1.0)));
        assert!(!hide(false, None));
    }

    /// With `ds_hud_hints_follow_ah 0`, its default, a demo shows its hints
    /// as recorded whatever the viewer's `_ah`, as stock playback does.
    #[test]
    fn follow_off_shows_hints_as_recorded_whatever_ah() {
        for playing in [true, false] {
            for ah in [Some(0.0), Some(1.0), None] {
                assert!(!hide_hints(false, || playing, || ah), "{playing} {ah:?}");
            }
        }
        assert_eq!(DEFAULT, "0");
    }

    /// `_ah` is never read with the cvar off or outside a demo, and demo
    /// playback is not asked about with the cvar off (#1819: off, the hook
    /// leaves `_ah` alone entirely).
    #[test]
    fn ah_is_read_only_with_follow_on_during_a_demo() {
        use std::cell::Cell;
        for follow in [false, true] {
            for playing in [false, true] {
                let asked_playing = Cell::new(false);
                let read_ah = Cell::new(false);
                hide_hints(
                    follow,
                    || {
                        asked_playing.set(true);
                        playing
                    },
                    || {
                        read_ah.set(true);
                        Some(0.0)
                    },
                );
                assert_eq!(
                    asked_playing.get(),
                    follow,
                    "follow {follow} playing {playing}"
                );
                assert_eq!(
                    read_ah.get(),
                    follow && playing,
                    "follow {follow} playing {playing}"
                );
            }
        }
    }

    #[test]
    fn the_pattern_is_hex_or_wildcard_and_starts_on_the_stock_mov() {
        let tokens: Vec<&str> = PATTERN.split_whitespace().collect();
        assert_eq!(
            tokens[0], "A1",
            "mov eax, [abs32]: the byte the stub replaces"
        );
        assert!(tokens.len() > HIDDEN.len());
        for token in &tokens {
            assert!(
                *token == "??" || u8::from_str_radix(token, 16).is_ok(),
                "{token:?}"
            );
        }
    }

    /// `ShowHintMessage` takes one argument and its tail-jump returns with `ret 4`,
    /// so the stub must pop exactly four bytes.
    #[test]
    fn the_stub_is_ret_4() {
        assert_eq!(HIDDEN, [0xc2, 0x04, 0x00]);
    }

    /// The panel offset and `SetVisible` slot are the ones the pattern pins
    /// in `ShowHintMessage`'s own code (`mov ecx, [esi+0x14]`, `jmp [edx+0x74]`).
    #[test]
    fn close_uses_the_offsets_show_hint_uses() {
        assert!(PATTERN.contains(&format!("8B 4E {HINT_PANEL_OFFSET:02X} 5E")));
        assert!(PATTERN.ends_with(&format!("FF 62 {:02X}", SET_VISIBLE_SLOT * 4)));
        let call: Vec<&str> = VIEWPORT_CALL.split_whitespace().collect();
        assert_eq!(&call[..VIEWPORT_AT], &["8B", "0D"], "mov ecx, [abs32]");
        assert!(
            call[VIEWPORT_AT..VIEWPORT_AT + 4]
                .iter()
                .all(|t| *t == "??")
        );
        assert!(
            VIEWPORT_CALL.ends_with(&format!("FF 52 {:02X}", 5 * 4)),
            "slot 5, ShowHintMessage"
        );
    }

    #[test]
    fn the_stubbed_pattern_is_the_pattern_with_ret_4_in_front() {
        let stubbed = stubbed_pattern();
        let a: Vec<&str> = PATTERN.split_whitespace().collect();
        let b: Vec<&str> = stubbed.split_whitespace().collect();
        assert_eq!(a.len(), b.len());
        assert_eq!(&b[..3], &["C2", "04", "00"]);
        assert_eq!(&a[3..], &b[3..]);
    }

    #[test]
    fn stock_bytes_survive_the_round_trip() {
        let bytes = [0xa1, 0xd0, 0x88];
        assert_eq!(unpack(pack(bytes)), bytes);
    }
}
