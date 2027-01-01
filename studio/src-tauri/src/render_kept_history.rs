// studio/src-tauri/src/render_kept_history.rs
//
// The render history of a take Studio deleted, read from the record it kept
// (#1527). A child module of `render_manager`, whose `HistoryEntry` it fills.

use super::{HistoryEntry, history_entries};
use native::hlcr::take_meta::{RenderAttempt, read_kept_history};
use native::sys::cloud_file::CloudCheck;
use std::path::Path;

/// The render history of a take whose folder is gone, oldest first; empty when
/// Studio kept no record of it.
pub(crate) fn kept_history_for(take_folder: &str, cloud: &mut CloudCheck) -> Vec<HistoryEntry> {
    gone_take_entries(read_kept_history(Path::new(take_folder)), cloud)
}

/// The `attempts` of a take that is gone. No file is left to tell when it was
/// recorded, so its newest render does, and a render of another take in the
/// record is still told apart (#2365).
fn gone_take_entries(attempts: Vec<RenderAttempt>, cloud: &mut CloudCheck) -> Vec<HistoryEntry> {
    let recorded = attempts
        .last()
        .and_then(|attempt| attempt.take_recorded_unix_ms);
    history_entries(attempts, recorded, cloud)
}

#[cfg(test)]
mod tests {
    use super::super::tests::attempt;
    use super::*;
    use native::hlcr::take_meta::RenderOutcome;

    /// A take that is gone has no files to tell when it was recorded: its newest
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
