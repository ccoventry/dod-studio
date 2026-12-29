//! The copies a capture batch plays in place of its demos: a trimmed copy of
//! a demo over the engine's entity limit (#207, `trimmed_demos`) and, when
//! the hook DLL runs the batch with `viewdemo`, a converted copy of a
//! protocol-47 demo (#1549, `protocol48_demos`). The originals are never
//! written.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use native::capture_engine::CaptureJob;
use native::patch::copy_cache::Pins;
use native::patch::settled_demo::CheckedDemos;
use native::patch::{PatchJob, PatcherConfig};

use crate::capture_batch_end::PreGameEnd;

/// What a batch plays from. Hold `pins` until the batch's game is done with
/// the copies: they keep them from being pruned.
pub struct PlayedCopies {
    /// Each original's trimmed copy (originals under the limit aren't in
    /// it): what a patched batch patches from.
    pub trimmed: HashMap<String, PathBuf>,
    /// The file a hook-run batch plays for each original: its converted
    /// copy, else its trimmed copy (neither: the original plays).
    pub hook_plays: HashMap<String, PathBuf>,
    pub pins: (Pins, Pins),
    /// The demos under the limit, as they were checked.
    originals: CheckedDemos,
}

impl PlayedCopies {
    /// What the capture engine plays for `patched`, the jobs whose files are
    /// written (none for a batch the hook DLL runs). Asked once everything is
    /// made, just before the game starts: `Err` (logged) when a demo the batch
    /// plays, or patched or converted, from its original isn't the file that
    /// was checked any more, and the batch must not start.
    pub fn capture_jobs(
        &self,
        patched: Vec<PatchJob>,
        config: &PatcherConfig,
    ) -> Result<Vec<CaptureJob>, PreGameEnd> {
        crate::trimmed_demos::check_originals(&self.originals).map_err(|line| {
            native::log_markdown(&crate::messages::batch::batch_not_started(&line));
            PreGameEnd::Failed(line)
        })?;
        Ok(patched
            .into_iter()
            .map(|job| CaptureJob {
                clip_waits: native::capture_engine::patched_clips::clip_waits(&job.blocks, config),
                patched_demo_path: job.output_demo,
            })
            .collect())
    }
}

/// Makes (or reuses) the copies `jobs` play from, reporting each step on the
/// Capture footer. `Err` is how the batch ends: a demo that can't be trimmed
/// or converted or a copy with no room (`Failed`), or Cancel (`Cancelled`).
pub fn prepare(
    app: &tauri::AppHandle,
    jobs: &[PatchJob],
    config: &PatcherConfig,
    cancel: &AtomicBool,
) -> Result<PlayedCopies, PreGameEnd> {
    let trimmed = crate::trimmed_demos::for_batch(app, jobs, &config.game_path, cancel)?;
    let converted = crate::protocol48_demos::for_batch(app, jobs, &trimmed.copies, config, cancel)?;
    Ok(PlayedCopies {
        hook_plays: crate::protocol48_demos::plays_from(&trimmed.copies, &converted.copies),
        trimmed: trimmed.copies,
        pins: (trimmed.pins, converted.pins),
        originals: trimmed.originals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_demo_replaced_after_its_check_ends_the_batch_before_its_game_starts() {
        let mut demo = crate::test_support::CheckedDemo::new("batch_replaced");
        let copies = PlayedCopies {
            trimmed: HashMap::new(),
            hook_plays: HashMap::new(),
            pins: Default::default(),
            originals: std::mem::take(&mut demo.originals),
        };
        let config = PatcherConfig::default();
        assert!(copies.capture_jobs(Vec::new(), &config).is_ok());
        demo.replace();
        assert!(matches!(
            copies.capture_jobs(Vec::new(), &config),
            Err(PreGameEnd::Failed(line)) if line.starts_with("a.dem could not be read")
        ));
    }
}
