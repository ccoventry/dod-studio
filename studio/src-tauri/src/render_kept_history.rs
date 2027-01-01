// studio/src-tauri/src/render_kept_history.rs
//
// The render history of a clip Studio captured, with its take there or deleted
// since: then it is read from the record Studio kept (#1527). A child module of
// `render_manager`, whose `HistoryEntry` it fills.

use super::{HistoryEntry, history_entries};
use native::hlcr::take_meta::{RenderAttempt, read_clip_history};
use native::hlcr::take_recorded::recorded_times_in;
use native::sys::cloud_file::CloudCheck;
use std::path::Path;

/// The render history of the clip whose take folder this is or was, oldest
/// first; empty when neither its own file nor a kept record holds one.
pub(crate) fn clip_history_for(take_folder: &str, cloud: &mut CloudCheck) -> Vec<HistoryEntry> {
    let take_folder = Path::new(take_folder);
    let attempts = read_clip_history(take_folder);
    // A clip with no history needs no look at its files.
    if attempts.is_empty() || !take_folder.is_dir() {
        return gone_take_entries(attempts, cloud);
    }
    history_entries(attempts, &recorded_times_in(take_folder), cloud)
}

/// The `attempts` of a take that is gone. No file is left to tell when it was
/// captured, so its newest render does: the record holds another take's before
/// it, when a batch copied those in as it ended (#2365). Where the clip was
/// never rendered, that newest one is another take's too, which the project
/// tells by its session's start (project_renders.js).
fn gone_take_entries(attempts: Vec<RenderAttempt>, cloud: &mut CloudCheck) -> Vec<HistoryEntry> {
    let recorded = attempts
        .last()
        .and_then(|attempt| attempt.take_recorded_unix_ms);
    history_entries(attempts, recorded.as_slice(), cloud)
}

#[cfg(test)]
mod tests {
    use super::super::tests::attempt;
    use super::*;
    use native::hlcr::take_meta::RenderOutcome;

    /// A take that is gone has no files to tell when it was captured: its newest
    /// render does, so another take's, kept in the same record, still isn't its.
    #[test]
    fn a_gone_takes_newest_render_tells_which_of_its_record_are_its_own() {
        let recorded_at = |at| RenderAttempt {
            take_recorded_unix_ms: Some(at),
            ..attempt("all", RenderOutcome::Finished, "E:/out/clip.mov")
        };
        let own = |attempts| -> Vec<bool> {
            gone_take_entries(attempts, &mut CloudCheck::new())
                .iter()
                .map(|h| h.may_be_its_render)
                .collect()
        };
        assert_eq!(
            own(vec![recorded_at(10_000), recorded_at(90_000)]),
            [false, true]
        );
        let older_build = attempt("all", RenderOutcome::Finished, "E:/out/clip.mov");
        assert_eq!(own(vec![older_build]), [true]);
    }
}
