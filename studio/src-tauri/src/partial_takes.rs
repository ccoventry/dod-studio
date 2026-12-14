//! Takes the take check (`capture_manager`'s `check_takes`) finds partial
//! by their own files: a video that stops well before its audio (#1105),
//! and a take written while its capture drive went away that its files
//! can't show whole (#2014). Each is marked not captured and not
//! renderable, so Finish clips and the take clean-up leave it alone.

use crate::capture_manager::{CaptureManifest, VerifiedBlock};

/// Marks every take whose video stops well before its audio as partial
/// (#1105): not captured, not renderable, so Finish clips and the take
/// clean-up leave it alone. Takes with nothing on disk, or whose lengths
/// can't be read cheaply (OBS, AGR), are left as they are.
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
    let judge = |i: usize| {
        native::hlcr::take_length::short_take(&manifest.blocks[i].take_folder, manifest.capture_fps)
    };
    let mut short: Vec<(usize, native::hlcr::take_length::ShortTake)> = verified
        .iter()
        .enumerate()
        .filter(|(_, v)| v.captured && !v.rendered)
        .filter_map(|(i, _)| judge(i).map(|s| (i, s)))
        .collect();
    if let Some(settle) = settle
        && !short.is_empty()
    {
        std::thread::sleep(settle);
        short = short
            .into_iter()
            .filter_map(|(i, _)| judge(i).map(|s| (i, s)))
            .collect();
    }
    for (i, s) in short {
        let v = &mut verified[i];
        v.short_take = Some(s);
        v.cut_short = true;
        v.captured = false;
        v.renderable = false;
    }
}

/// Marks each take Render While Capturing saw its capture drive go away
/// while it was written (`drive_went`, block indexes, #2014) as partial
/// unless its files show it whole (`take_length::unconfirmed_take`): not
/// captured, not renderable, its lengths as `short_take`. Such a take was
/// never handed to the Render tab, so it is still on disk, and only its
/// files can tell. Returns the blocks marked.
pub(crate) fn mark_drive_went_takes(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    drive_went: &[usize],
) -> Vec<usize> {
    let mut marked = Vec::new();
    for &i in drive_went {
        let (Some(v), Some(block)) = (verified.get_mut(i), manifest.blocks.get(i)) else {
            continue;
        };
        if !v.captured || v.rendered || v.short_take.is_some() {
            continue;
        }
        if let Some(lengths) =
            native::hlcr::take_length::unconfirmed_take(&block.take_folder, manifest.capture_fps)
        {
            v.short_take = Some(lengths);
            v.cut_short = true;
            v.captured = false;
            v.renderable = false;
            marked.push(i);
        }
    }
    marked
}
