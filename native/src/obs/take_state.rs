//! What Studio saw of one OBS take, kept beside it on disk (#20, #1109).
//!
//! In OBS mode Studio starts and stops every clip's recording, and only
//! Studio knows when OBS started it late. Both live in the Studio that ran
//! the batch. When it closes or crashes mid-batch, the next start's catch-up
//! (`batch_catch_up.rs`) has only the takes on disk, and an OBS take reads as
//! whole however it ended: a recording nobody stopped, or one missing its
//! opening. So the session writes what it saw into the block folder as it
//! happens:
//!
//! - **recording** while OBS records the clip, cleared when Studio stops it.
//!   Still set after the batch means Studio never stopped that recording:
//!   it closed mid-clip, and the take is not the clip as planned.
//! - **started late**, kept after the stop: the take is missing the clip's
//!   opening.
//! - **salvaged**: OBS's `StopRecord` failed at the clip's end (its
//!   recording had already ended, or the connection dropped), and the take
//!   is whatever OBS wrote before that (#2066): cut off, not the whole clip.
//!
//! A whole take that started in time leaves no file. An older Studio that
//! finds one counts it as part of the take, as it counted the take before.

use std::path::Path;

/// The file, in the block folder beside `dodstudio_take.json`. Listed in
/// `take_meta::is_metadata`, so it never counts as captured output.
pub const FILE: &str = "dodstudio_obs_take.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObsTakeState {
    /// OBS was recording this clip and Studio had not stopped it yet.
    #[serde(default)]
    pub recording: bool,
    /// OBS started recording this many ms after the clip's first frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_late_ms: Option<u64>,
    /// The take was salvaged from what OBS left after its stop failed
    /// (#2066): a partial take.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub salvaged: bool,
}

/// Writes `state` into `block_folder`, or removes the file when there is
/// nothing to say. Best-effort: a recording must never fail over this file,
/// so a failure is logged and the batch carries on.
pub fn save(block_folder: &Path, state: ObsTakeState) {
    let path = block_folder.join(FILE);
    let result = if state == ObsTakeState::default() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    } else {
        serde_json::to_vec(&state)
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(&path, json))
    };
    if let Err(e) = result {
        crate::log_markdown(&crate::messages::obs_take_state_not_recorded(
            path.display(),
            e,
        ));
    }
}

/// What the session recorded for the take in `block_folder`, or `None`: no
/// file (a whole take, or one from before this existed) or one that can't be
/// read.
pub fn read(block_folder: &Path) -> Option<ObsTakeState> {
    serde_json::from_slice(&std::fs::read(block_folder.join(FILE)).ok()?).ok()
}

/// Whether the take in `block_folder` was salvaged after OBS's stop failed
/// (#2066): cut off where OBS's recording ended, so a partial take.
pub fn is_salvaged(block_folder: &Path) -> bool {
    read(block_folder).is_some_and(|s| s.salvaged)
}

/// Why an OBS take is not the whole clip, for the Render tab's list and take
/// cleanup (#2110), which find the take by its folder rather than through the
/// batch that recorded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum PartialTake {
    /// OBS started recording `ms` after the clip's first frame (#1109): the
    /// opening is missing.
    StartedLate { ms: u64 },
    /// OBS's stop failed at the clip's end (#2066): may be cut off.
    Salvaged,
    /// Studio never saw this recording stop (it closed mid-clip or while the
    /// stop was answered): not the clip as planned.
    NotStopped,
}

impl ObsTakeState {
    /// Why this take is partial, or `None` for a whole one. One reason per
    /// take, in the order the batch names them: a late start before a failed
    /// stop (#2066's order), and a stop Studio never saw last.
    pub fn partial(&self) -> Option<PartialTake> {
        if let Some(ms) = self.started_late_ms {
            Some(PartialTake::StartedLate { ms })
        } else if self.salvaged {
            Some(PartialTake::Salvaged)
        } else if self.recording {
            Some(PartialTake::NotStopped)
        } else {
            None
        }
    }
}

/// Why the take in `take_folder` is partial, read from the state file beside
/// it. The scan hands out an OBS take as `<block>/take0000` while the session
/// writes the file into `<block>`, so a folder named like HLAE's numbered
/// `take*` level is looked up in its block too. `None` for a whole take, a
/// take of another capture mode (no file), or a file that can't be read.
pub fn partial_take(take_folder: &Path) -> Option<PartialTake> {
    if let Some(state) = read(take_folder) {
        return state.partial();
    }
    let numbered = take_folder
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("take"));
    if !numbered {
        return None;
    }
    read(take_folder.parent()?)?.partial()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_recording_is_kept_until_it_stops_and_a_late_start_after() {
        let block = Scratch::new("obs_take_state");
        assert_eq!(read(block.path()), None);

        save(
            block.path(),
            ObsTakeState {
                recording: true,
                started_late_ms: None,
                salvaged: false,
            },
        );
        assert_eq!(read(block.path()).map(|s| s.recording), Some(true));

        let late = ObsTakeState {
            recording: false,
            started_late_ms: Some(605),
            salvaged: false,
        };
        save(block.path(), late);
        assert_eq!(read(block.path()), Some(late));

        // A stop that failed: salvaged, kept with the late start (#2066).
        let salvaged = ObsTakeState {
            salvaged: true,
            ..late
        };
        save(block.path(), salvaged);
        assert_eq!(read(block.path()), Some(salvaged));
        assert!(is_salvaged(block.path()));

        // Stopped in time: nothing left to say, no file.
        save(block.path(), ObsTakeState::default());
        assert!(!block.path().join(FILE).exists());
        assert!(!is_salvaged(block.path()));
        // Saying nothing twice is fine.
        save(block.path(), ObsTakeState::default());
    }

    #[test]
    fn a_file_that_does_not_parse_says_nothing() {
        let block = Scratch::new("obs_take_state_bad");
        std::fs::write(block.path().join(FILE), b"not json").unwrap();
        assert_eq!(read(block.path()), None);
        // A newer build's extra fields don't stop an older one reading it.
        std::fs::write(
            block.path().join(FILE),
            br#"{"recording":true,"something_new":1}"#,
        )
        .unwrap();
        assert_eq!(read(block.path()).map(|s| s.recording), Some(true));
        // A file from before #2066 has no `salvaged`: not salvaged.
        assert!(!is_salvaged(block.path()));
    }

    #[test]
    fn a_take_is_partial_for_one_reason_late_start_first() {
        let state = |recording, late: Option<u64>, salvaged| ObsTakeState {
            recording,
            started_late_ms: late,
            salvaged,
        };
        assert_eq!(state(false, None, false).partial(), None);
        assert_eq!(
            state(false, Some(605), true).partial(),
            Some(PartialTake::StartedLate { ms: 605 })
        );
        assert_eq!(
            state(false, None, true).partial(),
            Some(PartialTake::Salvaged)
        );
        assert_eq!(
            state(true, None, false).partial(),
            Some(PartialTake::NotStopped)
        );
        assert_eq!(
            state(true, Some(40), false).partial(),
            Some(PartialTake::StartedLate { ms: 40 })
        );
    }

    #[test]
    fn the_scans_take_folder_finds_the_state_in_its_block() {
        let block = Scratch::new("obs_take_state_partial");
        let take = block.path().join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        // A whole take leaves no file.
        assert_eq!(partial_take(&take), None);
        assert_eq!(partial_take(block.path()), None);

        save(
            block.path(),
            ObsTakeState {
                salvaged: true,
                ..ObsTakeState::default()
            },
        );
        assert_eq!(partial_take(&take), Some(PartialTake::Salvaged));
        assert_eq!(partial_take(block.path()), Some(PartialTake::Salvaged));
        // A folder that isn't HLAE's numbered level doesn't borrow its
        // parent's state: the stream folder, or another block's take.
        assert_eq!(partial_take(&take.join("all")), None);
        let other = block.path().join("not_a_take");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(partial_take(&other), None);
    }

    #[test]
    fn the_reason_reaches_the_frontend_tagged() {
        assert_eq!(
            serde_json::to_value(PartialTake::StartedLate { ms: 605 }).unwrap(),
            serde_json::json!({ "why": "started_late", "ms": 605 })
        );
        assert_eq!(
            serde_json::to_value(PartialTake::Salvaged).unwrap(),
            serde_json::json!({ "why": "salvaged" })
        );
        assert_eq!(
            serde_json::to_value(PartialTake::NotStopped).unwrap(),
            serde_json::json!({ "why": "not_stopped" })
        );
    }
}
