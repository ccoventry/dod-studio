//! Takes the take check (`capture_manager`'s `check_takes`) finds partial
//! by their own files: a video that stops well before its audio or holds no
//! frames (#1105), a recording HLAE never finished (#2014), and a take
//! written while its capture drive went away that its files can't show
//! whole (#2014). Each is marked not captured and not renderable, with why
//! (`VerifiedBlock::short_take`), so Finish clips and the take clean-up
//! leave it alone.

use crate::capture_manager::{CaptureManifest, CutBy, Records, VerifiedBlock, mark_cut_short};
use native::hlcr::take_length::{self, PartialTake};

/// What the take check does with a watched batch's takes once it has found
/// them on disk, in order: every captured, unrendered take judged by its own
/// files ([`mark_files_partial`]: short or no frames, then a sound file HLAE
/// never finished, then, for a take on `drive_went`, whether its files show
/// it whole), then the clip the batch's end cut ([`mark_cut_short`]), whose
/// reason replaces whatever its files said: the cut clip's sound is
/// unfinished too, and Cancel or the game closing is why. `drive_went`:
/// block indexes Render While Capturing saw their capture drive go under,
/// read after the takes were (a settle's look in between counts).
pub(crate) fn mark_ended_batch_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    drive_went: &[usize],
    records: Records,
    cut_by: CutBy,
    settle: Option<std::time::Duration>,
) {
    mark_files_partial(manifest, verified, drive_went, settle);
    mark_cut_short(manifest, verified, records, cut_by);
}

/// Marks every take whose video stops well before its audio, or holds no
/// frames, as partial (#1105, `take_length::short_take`), for a batch
/// caught up on after a restart, whose unfinished takes are named by why
/// they ended instead (`catch_up_takes::apply_unfinished_takes`). Takes with
/// nothing on disk, or whose frames can't be counted (OBS, AGR: no video
/// frames), are left as
/// they are.
pub(crate) fn mark_short_takes(manifest: &CaptureManifest, verified: &mut [VerifiedBlock]) {
    let judged = judge_takes(manifest, verified, None, |block_folder, fps, _| {
        take_length::short_take(block_folder, fps)
    });
    mark_all(verified, judged);
}

/// Marks each captured, unrendered take its own files show partial, each
/// read once (`take_length::partial_take`): short or with no frames, then
/// a sound file HLAE never finished, which a drive that went and came back
/// while the clip recorded leaves whether or not anything saw it go (the
/// batch's last clip, a hold, a gap between two looks, a batch without
/// Render While Capturing), an AGR take's included; then, for a take on
/// `drive_went`, one whose files can't show it whole (OBS, no sound, AGR).
/// Such a take was never handed to the Render tab, so it is still on disk.
///
/// With `settle`, a take found partial is looked at once more after it:
/// the game is killed the moment the batch ends, and HLAE may still be
/// finishing the last take (an AVI header that reads 0 frames, a sound
/// file whose size it fills in at the stop).
pub(crate) fn mark_files_partial(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    drive_went: &[usize],
    settle: Option<std::time::Duration>,
) {
    let judged = judge_takes(manifest, verified, settle, |block_folder, fps, i| {
        take_length::partial_take(block_folder, fps, drive_went.contains(&i))
    });
    mark_all(verified, judged);
}

/// Each captured, unrendered take `judge` (take folder, capture rate, block
/// index) finds partial, looked at again after `settle` when it found any.
/// A take already marked partial is no longer captured, so it keeps its
/// first cause.
fn judge_takes(
    manifest: &CaptureManifest,
    verified: &[VerifiedBlock],
    settle: Option<std::time::Duration>,
    judge: impl Fn(&std::path::Path, i32, usize) -> Option<PartialTake>,
) -> Vec<(usize, PartialTake)> {
    let judge_block = |i: usize| {
        manifest
            .blocks
            .get(i)
            .and_then(|block| judge(&block.take_folder, manifest.capture_fps, i))
    };
    let partial: Vec<(usize, PartialTake)> = verified
        .iter()
        .enumerate()
        .filter(|(_, v)| v.captured && !v.rendered)
        .filter_map(|(i, _)| judge_block(i).map(|p| (i, p)))
        .collect();
    match settle {
        Some(settle) if !partial.is_empty() => {
            std::thread::sleep(settle);
            partial
                .into_iter()
                .filter_map(|(i, _)| judge_block(i).map(|p| (i, p)))
                .collect()
        }
        _ => partial,
    }
}

fn mark_all(verified: &mut [VerifiedBlock], judged: Vec<(usize, PartialTake)>) {
    for (i, p) in judged {
        mark_partial(&mut verified[i], p);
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
