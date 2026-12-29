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

use crate::{engine, scan};

/// `g_iUser1` -- the spectator interface mode (1..4). See #269's survey,
/// `docs/goldsrc_client_dll_survey.md` §10.
const MODE_RVA: usize = 0xe8_8d4;
/// `g_iUser2` -- the followed player's entity index, or 0 when none is set.
/// Exhaustively confirmed as the only global the seven writers in
/// `client.dll` ever touch for this purpose.
const TARGET_RVA: usize = 0xe8_8d8;

/// `IN_AttackDown`'s call: `mov ecx, imm32; push 1 (IN_ATTACK); call rel32`.
const OBJECT_PATTERN: &str = "B9 ?? ?? ?? ?? 6A 01 E8";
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
pub(crate) const OBS_IN_EYE: i32 = 4;

/// Whether `mode` ([`mode`]) is one of the two chase cameras.
pub fn is_chase(mode: Option<i32>) -> bool {
    matches!(mode, Some(OBS_CHASE_LOCKED | OBS_CHASE_FREE))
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
    // Safety: `base` is client.dll's, mapped for the session; the match lies
    // in its code, and the reads stay inside it (the call's rel32 is the four
    // bytes after the pattern's E8).
    unsafe {
        let call = scan::find_unique(base, OBJECT_PATTERN)
            .map_err(|why| format!("+attack's call -- {why}"))?;
        let object = std::ptr::read_unaligned((call + OBJECT_AT) as *const u32) as usize;
        let rel = std::ptr::read_unaligned((call + CALL_REL_AT) as *const i32);
        let target = (call + CALL_REL_AT + 4).wrapping_add_signed(rel as isize);
        if target != function {
            return Err(format!(
                "+attack calls +{:#x}, not the spectator buttons at +{:#x}",
                target.wrapping_sub(base),
                function - base
            ));
        }
        Ok(object)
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
        // The call's rel32 follows the pattern's E8.
        assert_eq!(tokens.len(), CALL_REL_AT);
    }
}
