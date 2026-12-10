//! The copies a capture batch plays in place of its demos: a trimmed copy of
//! a demo over the engine's entity limit (#207, `trimmed_demos`) and, when
//! the hook DLL runs the batch with `viewdemo`, a converted copy of a
//! protocol-47 demo (#1549, `protocol48_demos`). The originals are never
//! written.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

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
    /// `Err` (logged) when a demo the batch plays, or patched or converted,
    /// from its original isn't the file that was checked any more: the batch
    /// must not start. Asked once everything is made, just before the game
    /// starts.
    pub fn check_originals(&self) -> Result<(), PreGameEnd> {
        crate::trimmed_demos::check_originals(&self.originals).map_err(|line| {
            native::log_markdown(&crate::messages::batch::batch_not_started(&line));
            PreGameEnd::Failed(line)
        })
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
