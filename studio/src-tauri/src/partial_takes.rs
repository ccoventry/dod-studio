//! Takes the take check (`capture_manager`'s `check_takes`) finds partial
//! by their own files: a video that stops well before its audio or holds no
//! frames (#1105), a recording HLAE never finished (#2014), and a take
//! written while its capture drive went away that its files can't show
//! whole (#2014). Each is marked not captured and not renderable, with why
//! (`VerifiedBlock::short_take`), so Finish clips and the take clean-up
//! leave it alone.

use crate::capture_manager::{
    CaptureManifest, CutBy, Records, VerifiedBlock, folder_bytes, rendered_while_capturing,
};
use crate::capture_room_manager::SETTLE_LIMIT;
use crate::clip_verdicts::mark_cut_short;
use native::hlcr::take_length::{self, PartialTake};

/// What the take check does with a watched batch's takes once it has found
/// them on disk, in order: every captured, unrendered take judged by its own
/// files ([`mark_files_partial`]: a sound file HLAE never finished, then
/// short or no frames, then, for a take on `drive_went`, whether its files show
/// it whole), then the clip the batch's end cut ([`mark_cut_short`]), whose
/// reason replaces whatever its files said: the cut clip's sound is
/// unfinished too, and Cancel or the game closing is why. `drive_went`:
/// the block indexes Render While Capturing has seen their capture drive go
/// under so far, asked at each look at the takes (a settle's look during
/// the take check counts); `None` when it didn't run.
pub(crate) fn mark_ended_batch_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    drive_went: Option<&dyn Fn() -> Vec<usize>>,
    records: Records,
    cut_by: CutBy,
    settle: Option<std::time::Duration>,
) {
    mark_files_partial(manifest, verified, drive_went, settle);
    mark_cut_short(manifest, verified, records, cut_by);
}

/// Marks every take still captured whose video stops well before its
/// audio (or its plan, for a take with no sound, #2300), or holds no
/// frames, as partial (#1105, `take_length::short_take`), for a batch
/// caught up on after a restart. It runs after
/// `catch_up_takes::apply_unfinished_takes` has named each take HLAE never
/// finished by why it ended, so such a take keeps that cause even when its
/// video also reads no frames (#2014's step 47). Takes with nothing on disk,
/// or whose frames can't be counted (OBS, AGR: no video frames), are left
/// as they are.
pub(crate) fn mark_short_takes(manifest: &CaptureManifest, verified: &mut [VerifiedBlock]) {
    let judged = judge_takes(
        manifest,
        verified,
        None,
        None,
        |block_folder, fps, plan, _| take_length::short_take(block_folder, fps, plan),
    );
    mark_all(verified, judged);
}

/// Marks each captured, unrendered take its own files show partial, each
/// read once (`take_length::partial_take`): a sound file HLAE never
/// finished, which a drive that went and came back while the clip recorded
/// leaves whether or not anything saw it go (the batch's last clip, a hold,
/// a gap between two looks, a batch without Render While Capturing), an AGR
/// take's included; then short or with no frames; then, for a take on
/// `drive_went` at that look, one whose files can't show it whole (OBS, no
/// sound, AGR). Such a take was never handed to the Render tab, so it is
/// still on disk.
///
/// With `settle`, a take found partial is looked at again every `settle`
/// until its files stop growing (`take_length::still_short`): the game is
/// killed the moment the batch ends, and HLAE may still be finishing the last
/// take (an AVI header that reads 0 frames, a sound file whose size it fills
/// in at the stop). One wait is also taken when `drive_went` is given and a
/// take not on it can't show itself whole (no sound, AGR, OBS): a settling
/// take's look may yet see its drive gone. `drive_went` is asked again for
/// each look, and a take newly on it is looked at too.
fn mark_files_partial(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    drive_went: Option<&dyn Fn() -> Vec<usize>>,
    settle: Option<std::time::Duration>,
) {
    let judged = judge_takes(
        manifest,
        verified,
        settle,
        drive_went,
        take_length::partial_take,
    );
    mark_all(verified, judged);
}

/// Each captured, unrendered take `judge` (take folder, capture rate, the
/// block's plan, whether the block is on `drive_went`) finds partial. With `settle`, the
/// takes it found partial are looked at again every `settle` until they stop
/// growing, and any take `drive_went`, asked again, newly lists is looked at
/// after that. The wait is taken when a take was found partial, or when `drive_went` is given and a take
/// not on it would be partial were it listed (its files can't show it
/// whole), since only such a take can be turned partial by a late look; no
/// wait otherwise. A take already marked partial is no longer captured, so
/// it keeps its first cause.
///
/// A take Render While Capturing finished is left out: it renders only a
/// whole take, so a partial one it finished is what a delete that stopped
/// partway left. A partial take rendered by hand before the batch ends counts
/// as captured too: the history doesn't say who asked for the render.
fn judge_takes(
    manifest: &CaptureManifest,
    verified: &[VerifiedBlock],
    settle: Option<std::time::Duration>,
    drive_went: Option<&dyn Fn() -> Vec<usize>>,
    judge: impl Fn(
        &std::path::Path,
        i32,
        Option<&native::hlcr::take_plan::TakePlan>,
        bool,
    ) -> Option<PartialTake>,
) -> Vec<(usize, PartialTake)> {
    let judge_block = |i: usize, went: &[usize]| {
        manifest.blocks.get(i).and_then(|block| {
            judge(
                &block.take_folder,
                manifest.capture_fps,
                block.plan.as_ref(),
                went.contains(&i),
            )
            .filter(|_| !rendered_while_capturing(&block.take_folder))
        })
    };
    let unrendered: Vec<usize> = verified
        .iter()
        .enumerate()
        .filter(|(_, v)| v.captured && !v.rendered)
        .map(|(i, _)| i)
        .collect();
    let ask_went = || drive_went.map_or_else(Vec::new, |went| went());
    let first_went = ask_went();
    let partial: Vec<(usize, PartialTake)> = unrendered
        .iter()
        .filter_map(|&i| judge_block(i, &first_went).map(|p| (i, p)))
        .collect();
    let Some(settle) = settle else {
        return partial;
    };
    let a_late_look_counts = || {
        drive_went.is_some()
            && unrendered
                .iter()
                .any(|&i| !first_went.contains(&i) && judge_block(i, &[i]).is_some())
    };
    let mut judged = if partial.is_empty() {
        if a_late_look_counts() {
            std::thread::sleep(settle);
        }
        partial
    } else {
        take_length::still_short(
            partial,
            |i| judge_block(i, &ask_went()),
            |i| folder_bytes(&manifest.blocks[i].take_folder),
            settle,
            SETTLE_LIMIT,
        )
    };
    let went = ask_went();
    let newly_went = |i: usize| went.contains(&i) && !first_went.contains(&i);
    judged.extend(
        unrendered
            .into_iter()
            .filter(|&i| newly_went(i) && !judged.iter().any(|&(j, _)| j == i))
            .filter_map(|i| judge_block(i, &went).map(|p| (i, p)))
            .collect::<Vec<_>>(),
    );
    judged
}

/// Marks each judged take partial ([`mark_partial`]).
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
