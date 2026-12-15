//! Takes the take check (`capture_manager`'s `check_takes`) finds partial
//! by their own files: a video that stops well before its audio or holds no
//! frames (#1105), a recording HLAE never finished (#2014), and a take
//! written while its capture drive went away that its files can't show
//! whole (#2014). Each is marked not captured and not renderable, with why
//! (`VerifiedBlock::short_take`), so Finish clips and the take clean-up
//! leave it alone.

use crate::capture_manager::{CaptureManifest, VerifiedBlock};
use native::hlcr::take_length::{self, PartialTake};
use std::path::Path;

/// Marks every take whose video stops well before its audio, or holds no
/// frames, as partial (#1105, `take_length::short_take`). Takes with nothing
/// on disk, or whose lengths can't be read cheaply (OBS, AGR), are left as
/// they are.
///
/// With `settle`, a take that looks short is looked at once more after it:
/// the game is killed the moment the batch ends, and HLAE's FFmpeg may still
/// be writing the last take's AVI header, which reads as 0 frames until it
/// is finalised.
pub(crate) fn mark_short_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    settle: Option<std::time::Duration>,
) {
    mark_partial_takes(manifest, verified, settle, take_length::short_take);
}

/// Marks every take HLAE never finished as partial (#2014,
/// `take_length::cut_off_take`): a drive that went and came back while the
/// clip recorded leaves its sound file unfinished whether or not anything
/// saw the drive go (the batch's last clip, a hold, a gap between two looks,
/// a batch without Render While Capturing). Only for a batch Studio watched
/// end: one caught up after a restart names such a take by why it ended
/// (`catch_up_takes::apply_unfinished_takes`). `settle` as for
/// [`mark_short_takes`]: HLAE fills the sound file in at the stop.
pub(crate) fn mark_cut_off_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    settle: Option<std::time::Duration>,
) {
    mark_partial_takes(manifest, verified, settle, take_length::cut_off_take);
}

/// Marks each captured, unrendered take `judge` finds partial, looking
/// again after `settle` when it found any. A take already marked partial is
/// no longer captured, so it keeps its first cause.
fn mark_partial_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    settle: Option<std::time::Duration>,
    judge: fn(&Path, i32) -> Option<PartialTake>,
) {
    let judge_block = |i: usize| {
        manifest
            .blocks
            .get(i)
            .and_then(|block| judge(&block.take_folder, manifest.capture_fps))
    };
    let mut partial: Vec<(usize, PartialTake)> = verified
        .iter()
        .enumerate()
        .filter(|(_, v)| v.captured && !v.rendered)
        .filter_map(|(i, _)| judge_block(i).map(|p| (i, p)))
        .collect();
    if let Some(settle) = settle
        && !partial.is_empty()
    {
        std::thread::sleep(settle);
        partial = partial
            .into_iter()
            .filter_map(|(i, _)| judge_block(i).map(|p| (i, p)))
            .collect();
    }
    for (i, p) in partial {
        mark_partial(&mut verified[i], p);
    }
}

/// Marks each take Render While Capturing saw its capture drive go away
/// while it was written (`drive_went`, block indexes, #2014) as partial
/// unless its files show it whole (`take_length::unconfirmed_take`). What
/// is left for a take whose files prove nothing by themselves (OBS, AGR,
/// no sound): one cut off is already marked. Such a take was never handed
/// to the Render tab, so it is still on disk, and only its files can tell.
pub(crate) fn mark_drive_went_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    drive_went: &[usize],
) {
    for &i in drive_went {
        let (Some(v), Some(block)) = (verified.get_mut(i), manifest.blocks.get(i)) else {
            continue;
        };
        // A take marked partial already is no longer captured: it keeps
        // the cause its files gave.
        if !v.captured || v.rendered {
            continue;
        }
        if let Some(p) = take_length::unconfirmed_take(&block.take_folder, manifest.capture_fps) {
            mark_partial(v, p);
        }
    }
}

/// `v` is a partial take: not captured, not renderable, with why.
fn mark_partial(v: &mut VerifiedBlock, p: PartialTake) {
    v.short_take = Some(p);
    v.cut_short = true;
    v.captured = false;
    v.renderable = false;
}

#[cfg(test)]
#[path = "partial_takes_tests.rs"]
mod tests;
