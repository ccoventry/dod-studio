//! `ds_debug_log_spectator_target` — logs `CHudSpectator`'s own idea of who
//! is being followed side by side with the entity the engine actually
//! renders a first-person viewmodel for, whenever either one changes.
//!
//! ## Why two numbers, not one
//!
//! Issue #206 ("the camera wanders off the spectated player") was originally
//! measured from `anim_fix`'s per-frame `GetViewModel()` read -- the entity
//! index the *engine* is currently rendering a first-person view for. That
//! is a different thing from `CHudSpectator`'s own spectator-target globals,
//! `g_iUser1`/`g_iUser2` (interface mode / followed-player index,
//! `+0xe88d4`/`+0xe88d8`), which is what the spectator UI's `follow`,
//! `spec_next`/`spec_prev` and the auto-director's `DRC_CMD_EVENT` handling
//! all read and write.
//!
//! A from-scratch static pass (chasing #206 after #269's survey
//! found the mode global's real writer, `CHudSpectator::SetModes`)
//! exhaustively found **every** site in `client.dll` that writes
//! `g_iUser2` -- a whole-image byte search, not a guess -- and every one of
//! the seven is either gated on the auto-director cvar (`DRC_CMD_EVENT`,
//! confirmed absent from every local HLTV demo, per the earlier #206/#222
//! investigation) or driven by an explicit keypress
//! (`CHudSpectator::HandleButtonsDown`'s next/prev cycling), or is
//! `CHudSpectator::Reset` zeroing it at a handful of discrete transitions
//! (new demo, entering spectator UI) -- never a periodic, unprompted
//! switch. So whatever is actually moving the rendered view during ordinary
//! playback may not be `g_iUser2` changing at all, which would mean the fix
//! belongs in the engine's own view-entity selection (`hw.dll`, an
//! established harder target -- no RTTI, span-patched by HLAE, see
//! `docs/goldsrc_hw_dll_survey.md`) rather than in `CHudSpectator`.
//!
//! This module doesn't fix anything -- it settles which of those two it is,
//! cheaply, the next time someone can reproduce the wander live: if
//! `g_iUser2` stays constant while the viewmodel entity keeps changing, the
//! engine hypothesis is confirmed and `client.dll` patching is the wrong
//! layer to work in. #206 itself has since been fixed by `spectator_follow`
//! (`ds_spec_lock`); this stays as a diagnostic.
//!
//! ## Caveats
//!
//! The viewmodel-entity half piggybacks on `anim_fix`'s own per-frame
//! `GetViewModel()` read rather than duplicating that engine call, so it
//! only has fresh data while `ds_spec_match_pov` is on. Turn that on too
//! when using this to investigate #206 --
//! `g_iUser1`/`g_iUser2` are read directly here either way.
//!
//! This module's `poll` runs from `commands/poll.rs`'s per-frame *prologue*,
//! which fires before `anim_fix::apply()` (the crate's one per-frame
//! callback slot) on the same frame -- so the viewmodel-entity value it logs
//! is `apply()`'s *previous* frame's result, up to one frame stale. Good
//! enough for spotting "did the rendered view change without the target
//! changing" across dozens of frames, not for frame-exact correlation.
//!
//! Analysis subject: `dod/cl_dlls/client.dll`, 977,816 bytes, byte-identical
//! across the stock, pre-Anniversary and post-Anniversary installs.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crate::{engine, pe, scan};

/// `g_iUser1` -- the spectator interface mode (1..4). See #269's survey,
/// `docs/goldsrc_client_dll_survey.md` §10.
const MODE_RVA: usize = 0xe8_8d4;
/// `g_iUser2` -- the followed player's entity index, or 0 when none is set.
/// Exhaustively confirmed as the only global the seven writers in
/// `client.dll` ever touch for this purpose.
const TARGET_RVA: usize = 0xe8_8d8;

/// `IN_AttackDown`'s call: `mov ecx, imm32; push 1 (IN_ATTACK); call rel32`.
/// Only four fixed bytes, so not enough on its own: on some starts a second
/// place matched too (`+0x1ffc5`, #2363). [`attack_call`] takes the match
/// whose call reaches the spectator buttons.
const OBJECT_PATTERN: &str = "B9 ?? ?? ?? ?? 6A 01 E8 ?? ?? ?? ??";
/// Where the spectator HUD's address sits in [`OBJECT_PATTERN`].
const OBJECT_AT: usize = 1;
/// Where the call's `rel32` sits in [`OBJECT_PATTERN`].
const CALL_REL_AT: usize = 8;

pub static LOG: AtomicBool = AtomicBool::new(false);

static LAST_MODE: AtomicI32 = AtomicI32::new(i32::MIN);
static LAST_TARGET: AtomicI32 = AtomicI32::new(i32::MIN);
static LAST_VIEWMODEL: AtomicI32 = AtomicI32::new(i32::MIN);

fn read_i32(base: usize, rva: usize) -> Option<i32> {
    // Safety: rva is a fixed, confirmed offset into client.dll's own
    // .data section, read-only here.
    Some(unsafe { *((base + rva) as *const i32) })
}

/// `g_iUser1`'s values for the two chase cameras and the in-eye one.
const OBS_CHASE_LOCKED: i32 = 1;
const OBS_CHASE_FREE: i32 = 2;
/// `g_iUser1` in Free Look, where the camera flies by itself.
const OBS_ROAMING: i32 = 3;
pub(crate) const OBS_IN_EYE: i32 = 4;

/// Whether `mode` ([`mode`]) is one of the two chase cameras.
pub fn is_chase(mode: Option<i32>) -> bool {
    matches!(mode, Some(OBS_CHASE_LOCKED | OBS_CHASE_FREE))
}

/// Whether the camera flies by itself (Free Look).
pub fn is_roaming() -> bool {
    mode() == Some(OBS_ROAMING)
}

/// The player the in-eye camera is on, or `None` when the spectator camera is
/// in any other mode (or not up at all).
pub fn in_eye_target() -> Option<i32> {
    let base = engine::client_module_base()?;
    if read_i32(base, MODE_RVA)? != OBS_IN_EYE {
        return None;
    }
    read_i32(base, TARGET_RVA).filter(|target| *target > 0)
}

/// The player being watched, in first person or from a chase camera.
pub fn watched() -> Option<i32> {
    let mode = mode();
    if !is_chase(mode) && mode != Some(OBS_IN_EYE) {
        return None;
    }
    read_i32(engine::client_module_base()?, TARGET_RVA).filter(|target| *target > 0)
}

/// The spectator interface mode (`g_iUser1`): 0 while not spectating, 1..4
/// while the spectator camera is up.
pub fn mode() -> Option<i32> {
    read_i32(engine::client_module_base()?, MODE_RVA)
}

/// Where `g_iUser1` and `g_iUser2` are in the client loaded at `base`, for
/// `forcehltv_camera` and `spectator_stuck_pitch` to check the code that uses
/// them against.
pub fn camera_addresses(base: usize) -> (usize, usize) {
    (base + MODE_RVA, base + TARGET_RVA)
}

/// The address of `client.dll`'s spectator HUD (`CHudSpectator`, a static),
/// or why it can't be trusted: what `+attack` hands the spectator buttons.
pub(crate) fn spectator_hud(base: usize) -> Result<usize, String> {
    let function = crate::spectator_buttons::address()?;
    // Safety: `base` is client.dll's, mapped for the session; each match lies
    // in its code, and the reads stay inside the match.
    unsafe {
        let calls: Vec<(usize, usize)> = scan::find_all(base, OBJECT_PATTERN)
            .map_err(|why| format!("+attack's call -- {why}"))?
            .into_iter()
            .map(|at| (at, call_target(at)))
            .collect();
        let call = attack_call(&calls, function).map_err(|found| {
            format!(
                "+attack's call -- {found} of {} places that look like it reach the spectator \
                 buttons at +{:#x}, expected 1{} ({})",
                calls.len(),
                function - base,
                places(base, &calls),
                pe::identity_text(pe::image_identity(base as *mut u8))
            )
        })?;
        Ok(std::ptr::read_unaligned((call + OBJECT_AT) as *const u32) as usize)
    }
}

/// `": +0x1ffc5 calls +0x71234, ..."` for the first few of `calls`, or nothing
/// when there are none.
fn places(base: usize, calls: &[(usize, usize)]) -> String {
    const SHOWN: usize = 4;
    let list: Vec<String> = calls
        .iter()
        .take(SHOWN)
        .map(|(at, target)| {
            // A stray match can call to below the module.
            let target = target.wrapping_sub(base) as isize;
            let sign = if target < 0 { '-' } else { '+' };
            format!("+{:#x} calls {sign}{:#x}", at - base, target.unsigned_abs())
        })
        .collect();
    match list.is_empty() {
        true => String::new(),
        false if calls.len() > SHOWN => format!(": {}, ...", list.join(", ")),
        false => format!(": {}", list.join(", ")),
    }
}

/// Where the call in a match of [`OBJECT_PATTERN`] at `at` goes.
///
/// Safety: the match's twelve bytes at `at` are readable.
unsafe fn call_target(at: usize) -> usize {
    let rel = unsafe { std::ptr::read_unaligned((at + CALL_REL_AT) as *const i32) };
    (at + CALL_REL_AT + 4).wrapping_add_signed(rel as isize)
}

/// Of `calls`, each a match of [`OBJECT_PATTERN`] and where it calls, the one
/// that calls `function`; or how many do, when that isn't one.
fn attack_call(calls: &[(usize, usize)], function: usize) -> Result<usize, usize> {
    let mut reaching = calls.iter().filter(|(_, target)| *target == function);
    match (reaching.next(), reaching.count()) {
        (Some((at, _)), 0) => Ok(*at),
        (first, more) => Err(usize::from(first.is_some()) + more),
    }
}

/// `g_iUser1` and `g_iUser2` together, for `forcehltv_camera` to keep.
pub fn camera() -> Option<(i32, i32)> {
    let base = engine::client_module_base()?;
    Some((read_i32(base, MODE_RVA)?, read_i32(base, TARGET_RVA)?))
}

/// Puts `g_iUser1` and `g_iUser2` back to `camera`'s values.
pub fn set_camera((mode, target): (i32, i32)) {
    let Some(base) = engine::client_module_base() else {
        return;
    };
    // Safety: the same two ints of client.dll's writable .data `camera`
    // reads, written on the engine's thread like the client's own writes.
    unsafe {
        *((base + MODE_RVA) as *mut i32) = mode;
        *((base + TARGET_RVA) as *mut i32) = target;
    }
}

/// Called once per frame from `commands/poll.rs`'s per-frame prologue. Cheap: two
/// pointer reads and three atomic loads when off, which is the common case.
pub fn poll() {
    if !LOG.load(Ordering::Relaxed) {
        return;
    }
    let Some(base) = engine::client_module_base() else {
        return;
    };
    let Some(mode) = read_i32(base, MODE_RVA) else {
        return;
    };
    let Some(target) = read_i32(base, TARGET_RVA) else {
        return;
    };
    let viewmodel = crate::anim_fix::current_viewmodel_entity();

    let mode_changed = LAST_MODE.swap(mode, Ordering::Relaxed) != mode;
    let target_changed = LAST_TARGET.swap(target, Ordering::Relaxed) != target;
    let viewmodel_changed = LAST_VIEWMODEL.swap(viewmodel, Ordering::Relaxed) != viewmodel;

    if mode_changed || target_changed || viewmodel_changed {
        unsafe {
            crate::debug::report(&format!(
                "spectator_target: g_iUser1 (mode) = {mode}, g_iUser2 (CHudSpectator target) = {target}, \
                 GetViewModel() entity = {viewmodel} -- {}",
                if target_changed && !viewmodel_changed {
                    "CHudSpectator target changed but the rendered view didn't -- ordinary, e.g. a spec_next press"
                } else if !target_changed && viewmodel_changed {
                    "rendered view changed WITHOUT CHudSpectator's target changing -- the #206 engine hypothesis"
                } else if target_changed && viewmodel_changed {
                    "both changed together -- consistent with CHudSpectator driving the switch"
                } else {
                    "mode changed, target and view unchanged"
                }
            ))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2363: on some starts a second place matched the pattern too, and the
    /// spectator fixes that need this were off for the whole game.
    #[test]
    fn a_second_match_that_calls_elsewhere_does_not_hide_the_attack_call() {
        const BUTTONS: usize = 0x386a0;
        let attack = (0x3c5cb, BUTTONS);
        let stray = (0x1ffc5, 0x7_1234);
        assert_eq!(attack_call(&[attack], BUTTONS), Ok(0x3c5cb));
        assert_eq!(attack_call(&[stray, attack], BUTTONS), Ok(0x3c5cb));
        assert_eq!(attack_call(&[], BUTTONS), Err(0));
        assert_eq!(attack_call(&[stray], BUTTONS), Err(0));
        assert_eq!(attack_call(&[attack, attack], BUTTONS), Err(2));
    }

    /// [`spectator_hud`] over a made-up client: `sites` are (where, what it
    /// calls, the object it passes), each code like `+attack`'s call.
    fn hud_in_a_client_with(sites: &[(usize, usize, u32)]) -> Result<usize, String> {
        let mut image = vec![0u8; IMAGE];
        let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
        // The PE headers `pe::code_range` reads: one executable section.
        const NT: usize = 0x80;
        const SECTION: usize = NT + 24 + 0xe0;
        put(0, b"MZ");
        put(0x3c, &(NT as u32).to_le_bytes());
        put(NT, b"PE\0\0");
        put(NT + 6, &1u16.to_le_bytes());
        put(NT + 20, &0xe0u16.to_le_bytes());
        put(SECTION + 8, &((IMAGE - CODE) as u32).to_le_bytes());
        put(SECTION + 12, &(CODE as u32).to_le_bytes());
        put(SECTION + 36, &0x6000_0020u32.to_le_bytes());
        let buttons: Vec<u8> = crate::spectator_buttons::PATTERN
            .split_whitespace()
            .map(|token| u8::from_str_radix(token, 16).unwrap_or(0))
            .collect();
        put(BUTTONS, &buttons);
        for &(at, calls, object) in sites {
            put(at, &[0xb9]);
            put(at + OBJECT_AT, &object.to_le_bytes());
            put(at + 5, &[0x6a, 1, 0xe8]);
            let rel = calls as i32 - (at + CALL_REL_AT + 4) as i32;
            put(at + CALL_REL_AT, &rel.to_le_bytes());
        }
        let base = image.leak().as_mut_ptr();
        engine::set_client_module_for_test(base.cast());
        spectator_hud(base as usize)
    }

    const IMAGE: usize = 0x4000;
    const CODE: usize = 0x1000;
    const BUTTONS: usize = 0x2000;

    fn finds_the_call_that_reaches_the_buttons() {
        const LAST: usize = IMAGE - 12;
        const ELSEWHERE: usize = 0x1500;
        let stray_first = [(0x1100, ELSEWHERE, 0x11), (0x3000, BUTTONS, 0x22)];
        assert_eq!(hud_in_a_client_with(&stray_first), Ok(0x22));
        let stray_last = [(0x3000, BUTTONS, 0x33), (LAST, ELSEWHERE, 0x11)];
        assert_eq!(hud_in_a_client_with(&stray_last), Ok(0x33));
    }

    fn a_failed_search_says_what_it_found() {
        let why = hud_in_a_client_with(&[(0x1100, 0x1500, 0x11)]).unwrap_err();
        assert!(why.contains("0 of 1 places"), "{why}");
        assert!(why.contains(": +0x1100 calls +0x1500 (timestamp"), "{why}");
        let why = hud_in_a_client_with(&[]).unwrap_err();
        assert!(why.contains("expected 1 (timestamp"), "{why}");
        let twice = [(0x1100, BUTTONS, 0x11), (0x3000, BUTTONS, 0x22)];
        let why = hud_in_a_client_with(&twice).unwrap_err();
        assert!(why.contains("2 of 2 places"), "{why}");
    }

    #[test]
    fn the_attack_call_is_found_among_other_matches_in_the_clients_code() {
        crate::own_process::in_own_process(
            "spectator_target::tests::the_attack_call_is_found_among_other_matches_in_the_clients_code",
            finds_the_call_that_reaches_the_buttons,
        );
    }

    #[test]
    fn a_refused_search_names_the_places_and_the_build() {
        crate::own_process::in_own_process(
            "spectator_target::tests::a_refused_search_names_the_places_and_the_build",
            a_failed_search_says_what_it_found,
        );
    }

    #[test]
    fn a_calls_target_is_read_from_after_its_four_offset_bytes() {
        // mov ecx, 0x01a15da8; push 1; call -0x20
        let code = [
            0xb9u8, 0xa8, 0x5d, 0xa1, 0x01, 0x6a, 0x01, 0xe8, 0xe0, 0xff, 0xff, 0xff,
        ];
        let at = code.as_ptr() as usize;
        assert_eq!(unsafe { call_target(at) }, at + code.len() - 0x20);
    }

    #[test]
    fn offsets_are_four_bytes_apart() {
        // g_iUser1 and g_iUser2 are adjacent dwords -- confirmed independently
        // across CHudSpectator::Reset, ::SetModes and the DRC_CMD_EVENT
        // handler, not just asserted once.
        assert_eq!(TARGET_RVA - MODE_RVA, 4);
    }

    #[test]
    fn both_chase_cameras_count_and_no_other_mode() {
        for mode in [1, 2] {
            assert!(is_chase(Some(mode)), "{mode}");
        }
        for mode in [None, Some(0), Some(3), Some(4)] {
            assert!(!is_chase(mode), "{mode:?}");
        }
    }

    #[test]
    fn the_hud_offsets_sit_on_the_pattern() {
        let tokens: Vec<&str> = OBJECT_PATTERN.split_whitespace().collect();
        assert!(
            tokens[OBJECT_AT..OBJECT_AT + 4]
                .iter()
                .all(|token| *token == "??")
        );
        // The call's rel32 follows the E8 and ends the pattern.
        assert_eq!(tokens[CALL_REL_AT - 1], "E8");
        assert_eq!(tokens[CALL_REL_AT..], ["??"; 4]);
    }
}
