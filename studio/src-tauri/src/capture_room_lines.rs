//! What Render While Capturing writes to the activity log about a hold
//! (#1613): the lines built from the batch's blocks and the watcher's looks,
//! apart from the deciding and measuring in `capture_room_manager`.

use super::watch::{Check, Stuck};
use super::{ClipFigure, RoomBlock};
use native::hlcr::capture_room::RoomDecision;
use native::hlcr::take_cleanup::format_gb;
use std::path::Path;

/// What a hold that gives up adds about the partial takes on its drive:
/// space it could never get back, since they are kept for the user.
pub(super) fn partial_note(partial_bytes: u64, count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    format!(
        " ({} of the drive is {count} partial take{} kept for you to check, which Studio never deletes)",
        format_gb(partial_bytes),
        if count == 1 { "" } else { "s" }
    )
}

/// Why some of the batch's clips are checked against another figure than
/// their own (#1613), for the activity log; `None` when every clip has its
/// own, or the batch can't hold and so checks no room.
pub(super) fn unplanned_reason(blocks: &[RoomBlock], can_hold: bool) -> Option<String> {
    let unplanned = blocks.iter().filter(|b| b.planned_bytes.is_none()).count();
    if !can_hold || unplanned == 0 {
        return None;
    }
    if blocks.iter().any(|b| b.figure == ClipFigure::Unknown) {
        Some(crate::messages::capture::room_unplanned_headroom_reason(
            blocks.len(),
        ))
    } else {
        Some(crate::messages::capture::room_unplanned_borrowed_reason(
            unplanned,
            blocks.len(),
        ))
    }
}

/// The activity-log lines for a watch that waited for block `from`'s room
/// and moved to block `next` because the blocks in `slipped` started
/// meanwhile (#1497, #1613): one line per clip that started, so a full
/// drive later in the batch can be traced back to it, even when it is the
/// batch's last clip; then, with a clip left to hold for, where the hold
/// now lands.
pub(super) fn moved_lines(
    blocks: &[RoomBlock],
    from: usize,
    slipped: &[usize],
    next: usize,
    last: Option<&Check>,
) -> Vec<String> {
    let mut lines: Vec<String> = slipped
        .iter()
        .map(|&started| slip_line(blocks, from, started, last))
        .collect();
    if let Some(block) = blocks.get(next) {
        lines.push(crate::messages::capture::room_hold_moved_on(next + 1));
        lines.push(crate::messages::capture::room_renders_first(&drive_label(
            &block.folder,
        )));
    }
    lines
}

/// [`moved_lines`] for a hold that waited for block `from`'s gone drive
/// (#2014): that clip, if it started, is named with its drive, as one that
/// may have recorded into nothing; then, with a clip left, the hold lands
/// before it until its first look reads its drive. No drive's renders are
/// put first: that look picks the drive.
pub(super) fn drive_gone_moved_lines(
    blocks: &[RoomBlock],
    from: usize,
    slipped: &[usize],
    next: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = slipped
        .iter()
        .map(|&started| match blocks.get(started) {
            Some(block) if started == from => {
                crate::messages::capture::room_clip_slipped_drive_gone(
                    started + 1,
                    &block.drive_name,
                )
            }
            _ => crate::messages::capture::room_clip_slipped(started + 1),
        })
        .collect();
    if next < blocks.len() {
        lines.push(crate::messages::capture::room_hold_moved_on_unmeasured(
            next + 1,
        ));
    }
    lines
}

/// The line for clip `clip` (from 1), whose take in `block`'s folder didn't
/// settle (#2014): lost to a move after the clip before stopped
/// (`moved_late`), recorded toward a drive that is gone now (`drive_there`
/// false), or else not settled for another reason.
pub(super) fn unsettled_line(
    clip: usize,
    block: &RoomBlock,
    moved_late: bool,
    drive_there: bool,
) -> String {
    let folder = block.folder.display();
    if moved_late {
        crate::messages::capture::room_clip_moved_late_lost(clip, folder)
    } else if drive_there {
        crate::messages::capture::room_clip_did_not_settle(clip, folder)
    } else {
        crate::messages::capture::room_clip_drive_gone(clip, folder, &block.drive_name)
    }
}

/// The line for block `started`, which started while the hold waited for
/// block `from`'s room. `last` (the last look at `from`'s boundary) says what
/// it started with only when it is that block: a clip past a demo the hook
/// skipped, or the second of two that started between two looks, is another
/// clip, maybe on another drive.
pub(super) fn slip_line(
    blocks: &[RoomBlock],
    from: usize,
    started: usize,
    last: Option<&Check>,
) -> String {
    let clip = started + 1;
    let measured = last.filter(|_| started == from).zip(blocks.get(from));
    let Some((check, block)) = measured else {
        return crate::messages::capture::room_clip_slipped(clip);
    };
    let look = room_look(check, &block.folder);
    if check.free_bytes < check.needed_bytes {
        crate::messages::capture::room_clip_slipped_short(clip, look)
    } else {
        crate::messages::capture::room_clip_slipped_with_room(clip, look)
    }
}

/// The activity-log lines for a hold that began before clip `clip`, whose
/// own folder is `own`: what it needs, and the drive whose renders go first.
pub(super) fn holding_lines(clip: usize, own: &Path, check: &Check) -> [String; 2] {
    [
        crate::messages::capture::room_holding_after_clip(
            clip,
            format_gb(check.needed_bytes),
            format_gb(check.free_bytes),
            hold_reason(check),
        ),
        crate::messages::capture::room_renders_first(&drive_label(check.folder(own))),
    ]
}

/// A look's figures for a log line, on the drive they are for: the clip's
/// own folder is `own` ([`Check::folder`]).
pub(super) fn room_look(check: &Check, own: &Path) -> crate::messages::capture::RoomLook<String> {
    crate::messages::capture::RoomLook {
        needed: format_gb(check.needed_bytes),
        free: format_gb(check.free_bytes),
        drive: drive_label(check.folder(own)),
    }
}

/// Why a hold that can't end on its own stops the batch before clip `clip`,
/// whose own folder is `own`, on the drive `check` is for.
pub(super) fn stuck_reason(clip: usize, own: &Path, check: &Check, why: Stuck) -> String {
    let drive = drive_label(check.folder(own));
    match why {
        Stuck::CannotFit { short_bytes } => crate::messages::capture::room_cannot_fit_reason(
            clip,
            &drive,
            format_short(short_bytes),
        ),
        Stuck::Idle { short_bytes } => {
            crate::messages::capture::room_idle_reason(clip, &drive, format_short(short_bytes))
        }
    }
}

/// [`partial_note`] for the partial takes (block and bytes) on `volume`.
pub(super) fn partial_on(blocks: &[RoomBlock], partial: &[(usize, u64)], volume: &str) -> String {
    let there: Vec<u64> = partial
        .iter()
        .filter(|&&(i, _)| blocks.get(i).is_some_and(|b| b.volume == volume))
        .map(|&(_, bytes)| bytes)
        .collect();
    partial_note(there.iter().sum(), there.len())
}

/// A shortfall as GB, never "0.0 GB": a stop or hold is only ever short by
/// something, and a few MB short read as "needs 0.0 GB more" (#1684).
fn format_short(short_bytes: u64) -> String {
    format_gb(short_bytes.max(TENTH_GB))
}

/// The smallest figure [`format_gb`] prints as "0.1 GB".
const TENTH_GB: u64 = 1_073_741_824 / 10;

/// Why a hold began at the after-clip check, in words, for the holding line:
/// the raw decision name read "CannotFit" for holds that went on seconds
/// later (#1684).
pub(super) fn hold_reason(check: &Check) -> String {
    // Another drive with the free space: exports running there have claimed
    // part of it, or the clip can't be sent there until the game holds.
    if check.waiting_on.is_some() && check.free_bytes >= check.needed_bytes {
        return crate::messages::capture::ROOM_HOLD_NOT_SENT_YET.to_string();
    }
    match check.decision {
        // Held with less to come than it is short only when a take there
        // can't be priced yet (`capture_room::decide`).
        RoomDecision::Hold {
            short_bytes,
            reclaimable_bytes,
        } if reclaimable_bytes < short_bytes => {
            crate::messages::capture::room_hold_short_unpriced(format_short(short_bytes))
        }
        RoomDecision::Hold {
            short_bytes,
            reclaimable_bytes,
        } => crate::messages::capture::room_hold_short_reclaimable(
            format_short(short_bytes),
            format_gb(reclaimable_bytes),
        ),
        RoomDecision::CannotFit { short_bytes } if check.kept_uncounted => {
            crate::messages::capture::room_hold_short_before_kept(format_short(short_bytes))
        }
        RoomDecision::CannotFit { short_bytes } => {
            crate::messages::capture::room_hold_short_past_takes(format_short(short_bytes))
        }
        // A hold never begins on a clip that fits (`run_checks`).
        RoomDecision::Continue => crate::messages::capture::ROOM_HOLD_FITS.to_string(),
    }
}

/// The drive a block records to, as the player knows it (`F:`), for a
/// stopped batch's reason; the whole path when it has no drive letter.
pub(super) fn drive_label(folder: &Path) -> String {
    match folder.components().next() {
        Some(std::path::Component::Prefix(prefix)) => {
            prefix.as_os_str().to_string_lossy().into_owned()
        }
        _ => folder.display().to_string(),
    }
}
