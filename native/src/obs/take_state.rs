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
//! - **frozen**: the game froze while OBS recorded the clip, so its video
//!   holds a still picture that long ([`frozen_ms`](ObsTakeState::frozen_ms)):
//!   the clip itself is whole.
//! - **salvaged**: OBS's `StopRecord` failed at the clip's end (its
//!   recording had already ended, or the connection dropped), and the take
//!   is whatever OBS wrote before that (#2066): cut off, not the whole clip.
//! - **lead off**: OBS started well inside the clip's lead-in, or well ahead
//!   of it, so the clip is whole but its video holds less or more ahead of
//!   it than planned, or may do ([`lead_ms`](ObsTakeState::lead_ms)): its
//!   kill times would be off.
//! - **ran on**: the connection to OBS dropped as the clip ended, and the
//!   recording was stopped once it was back (`stop_retry`): the clip is
//!   whole, and its video runs on past it.
//! - **not recorded**: OBS's recording of the clip did not start (#2271),
//!   so whatever its folder holds is not the clip's recording.
//! - **cut by the batch's end**: the batch ended (Cancel, the game closing,
//!   an error) while OBS recorded this clip (#2115). The session's last stop
//!   succeeds, so only the batch knows; its take check writes this once it
//!   has found the clip (`clip_verdicts::mark_cut_short`).
//! - **cut by its demo's end**: the demo stopped while OBS recorded this clip,
//!   and the batch went on with the next one. The clip never reached its end.
//!
//! A whole take that started in time, a lead-in ahead, leaves no file. An older Studio that
//! finds one counts it as part of the take, as it counted the take before.

use std::path::Path;
use std::time::{Duration, Instant};

/// The file, in the block folder beside `dodstudio_take.json`. Listed in
/// `take_meta::is_metadata`, so it never counts as captured output.
pub const FILE: &str = "dodstudio_obs_take.json";

/// Where a new [`FILE`] is written before it is renamed over the old one.
/// Only a crash mid-write leaves one behind, and the next write replaces it.
pub const FILE_PARTIAL: &str = "dodstudio_obs_take.json.partial";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObsTakeState {
    /// OBS was recording this clip and Studio had not stopped it yet.
    #[serde(default)]
    pub recording: bool,
    /// The longest the game drew no frame while OBS recorded this clip, in ms
    /// (#2388), which the take checks tell from a demo with no camera data
    /// (`hlcr::take_checks`). The hook's watchdog measures it, so up to about
    /// a second over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen_ms: Option<u64>,
    /// OBS started recording this many ms after the clip's first frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_late_ms: Option<u64>,
    /// The most OBS can have recorded ahead of the clip's first frame, in ms
    /// (`client::RecordStarted::earliest`), so seconds more than it did when
    /// OBS was slow to start; kept only when that is clearly not the second a
    /// clip is given ([`LEAD_IN`]). A clip near its demo's start is planned
    /// with less, so what this means is the plan's to say
    /// (`hlcr::kill_times`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_ms: Option<u64>,
    /// OBS said it records within `client::RECORD_START_PROMPT` of Studio's
    /// ask, so [`lead_ms`](Self::lead_ms) counts from that word and not from
    /// the ask: the file holds about that much ahead of the clip, give or
    /// take that allowance (`hlcr::take_verdict`). Set only with `lead_ms`;
    /// a file from before it was kept reads as not prompt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lead_prompt: bool,
    /// The take was salvaged from what OBS left after its stop failed
    /// (#2066): a partial take.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub salvaged: bool,
    /// OBS's recording of this clip did not start (#2271): its folder could
    /// not be made or the start failed, so nothing in it is the clip's
    /// recording. Not a partial take: there is no take.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_recorded: bool,
    /// The batch ended while OBS recorded this clip (#2115): the take stops
    /// where the batch did, not at the clip's end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_by_batch_end: bool,
    /// The demo stopped while OBS recorded this clip and the batch went on
    /// without its end: the take stops where the session heard of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_by_demo_end: bool,
    /// The most the video runs on past the clip's end, in ms, when its stop
    /// came late (`stop_retry::StoppedClip::ran_on`). Longer than planned
    /// for that reason, it is no worse a take (`hlcr::take_checks`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran_on_ms: Option<u64>,
}

/// The lead-in a clip's recording has: the second from its `AUDIO_SYNC`, on
/// which OBS starts, to its `START_RECORD` (`obs::TRIGGER_MARKER`).
pub const LEAD_IN: Duration = Duration::from_secs(1);

/// How far a lead-in may be off and still count as whole: both moments are
/// when Studio read them, each up to a few tens of ms after it happened
/// (`obs::session::started_late`).
pub const LEAD_SLACK: Duration = Duration::from_millis(250);

/// The lead-in in ms of a recording OBS started at `obs_started` for a clip
/// whose first frame came at `clip_started`, when it is off [`LEAD_IN`] by
/// more than [`LEAD_SLACK`] either way; `None` for an ordinary one. A long
/// one is the game waiting on a go-ahead that came late: a still picture at
/// the head of the video when OBS recorded meanwhile, nothing there when it
/// was OBS that started late.
pub(super) fn odd_lead_ms(obs_started: Instant, clip_started: Instant) -> Option<u64> {
    let lead = clip_started.saturating_duration_since(obs_started);
    (lead.abs_diff(LEAD_IN) > LEAD_SLACK).then_some(lead.as_millis() as u64)
}

/// The state kept for the take in `take_folder` (its block folder, or the
/// `take0000` in it): `None` for a whole one with an ordinary lead-in, or a
/// take of another capture mode.
pub fn read_for_take(take_folder: &Path) -> Option<ObsTakeState> {
    [Some(take_folder), take_folder.parent()]
        .into_iter()
        .flatten()
        .find_map(read)
}

/// Puts `json` in place as `block_folder`'s state file, whole or not at all: a
/// crash or a full drive mid-write leaves the old one. Not flushed to the disk
/// first, unlike the take's own file (`take_record::replace_whole`): the
/// session writes this as a clip starts and stops, and mustn't wait for a
/// drive that OBS keeps busy. So a power cut can still leave a file that can't
/// be read, which reads as [`PartialTake::Unreadable`].
fn replace(block_folder: &Path, json: &[u8]) -> std::io::Result<()> {
    let partial = block_folder.join(FILE_PARTIAL);
    std::fs::write(&partial, json)
        .and_then(|()| std::fs::rename(&partial, block_folder.join(FILE)))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })
}

/// Whether `state` says that its take isn't the whole clip.
fn isnt_whole(state: &ObsTakeState) -> bool {
    state.partial().is_some() || state.not_recorded
}

/// Whether the file in `block_folder` keeps its take from reading as whole.
fn kept_as_not_whole(block_folder: &Path) -> bool {
    partial_at(block_folder).flatten().is_some()
        || read(block_folder).is_some_and(|state| isnt_whole(&state))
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
            .and_then(|json| replace(block_folder, &json))
    };
    if let Err(e) = result {
        if isnt_whole(&state) && !kept_as_not_whole(block_folder) {
            // With no file, or an older one of a whole take, this take would
            // read whole; an empty one reads as `PartialTake::Unreadable`.
            // Best-effort: the failure is logged below.
            let _ = std::fs::File::create(&path);
        }
        crate::log_markdown(&crate::messages::obs_take_state_not_recorded(
            path.display(),
            e,
        ));
    }
}

/// [`read`] for a caller that has to tell no file (`Ok(None)`: a whole take, or
/// one from before this existed) from one that is there and can't be read or
/// parsed, which says nothing about the take.
pub fn read_checked(block_folder: &Path) -> std::io::Result<Option<ObsTakeState>> {
    match std::fs::read(block_folder.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(std::io::Error::from),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// What the session recorded for the take in `block_folder`, or `None`: no
/// file (a whole take, or one from before this existed) or one that can't be
/// read.
pub fn read(block_folder: &Path) -> Option<ObsTakeState> {
    read_checked(block_folder).ok().flatten()
}

/// Whether the take in `block_folder` was salvaged after OBS's stop failed
/// (#2066): cut off where OBS's recording ended, so a partial take.
pub fn is_salvaged(block_folder: &Path) -> bool {
    read(block_folder).is_some_and(|s| s.salvaged)
}

/// Why a take is not the whole clip, for the Render tab's list and take
/// cleanup (#2110), which find the take by its folder rather than through the
/// batch that recorded it. All but the last two are an OBS take's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum PartialTake {
    /// OBS started recording `ms` after the clip's first frame (#1109): the
    /// opening is missing.
    StartedLate { ms: u64 },
    /// The batch ended while this clip recorded (#2115): it stops early.
    CutByBatchEnd,
    /// The demo stopped while this clip recorded, and the batch went on with
    /// the next one: the clip's end is missing.
    CutByDemoEnd,
    /// OBS's stop failed at the clip's end (#2066): may be cut off.
    Salvaged,
    /// Studio never saw this recording stop (it closed mid-clip or while the
    /// stop was answered): not the clip as planned.
    NotStopped,
    /// The state file is there but can't be read or parsed, so whether the
    /// take is whole can't be told: it is kept as partial.
    Unreadable,
    /// An HLAE take whose sound file was never finished
    /// (`hlcr::take_length::is_unfinished_take`): the game or HLAE ended
    /// mid-clip.
    SoundUnfinished,
    /// A reason a newer build saved: the recovery file holds these
    /// (`ClipData::partial`), and one it can't read would refuse it whole.
    #[serde(other)]
    Other,
}

impl ObsTakeState {
    /// Why this take is partial, or `None` for a whole one. One reason per
    /// take, in the order Last Batch names them: a late start, then the
    /// batch's or the demo's end cutting the clip, then a failed stop (#2066's
    /// order), and a stop Studio never saw last.
    pub fn partial(&self) -> Option<PartialTake> {
        if let Some(ms) = self.started_late_ms {
            Some(PartialTake::StartedLate { ms })
        } else if self.cut_by_batch_end {
            Some(PartialTake::CutByBatchEnd)
        } else if self.cut_by_demo_end {
            Some(PartialTake::CutByDemoEnd)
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
/// `take*` level is looked up in its block too. `None` for a whole take or a
/// take of another capture mode (no file). A file that is there but can't be
/// read or parsed (a crash mid-write leaves it empty, another program may hold
/// it) is [`PartialTake::Unreadable`]: take cleanup keeps what it can't tell.
pub fn partial_take(take_folder: &Path) -> Option<PartialTake> {
    if let Some(found) = partial_at(take_folder) {
        return found;
    }
    let numbered = take_folder
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("take"));
    if !numbered {
        return None;
    }
    partial_at(take_folder.parent()?).flatten()
}

/// The state file in `folder`: `None` when there is none, else why the take
/// is partial (`Some(None)` for a whole one).
fn partial_at(folder: &Path) -> Option<Option<PartialTake>> {
    match read_checked(folder) {
        Ok(state) => state.map(|state| state.partial()),
        Err(_) => Some(Some(PartialTake::Unreadable)),
    }
}

/// Makes the state file of a take the batch heard was salvaged say so
/// (#2110). The session notes a salvage in memory as well as on disk, since
/// the fault that failed the stop can fail that write too; the Render tab and
/// take cleanup only have the disk, so the batch's end writes it again once
/// the drive may be back. A write that fails again is logged by [`save`].
pub fn note_salvaged(block_folder: &Path) {
    let state = read(block_folder).unwrap_or_default();
    if state.salvaged {
        return;
    }
    save(
        block_folder,
        ObsTakeState {
            recording: false,
            salvaged: true,
            ..state
        },
    );
}

/// Makes the state file of the clip the batch's end cut say so (#2115). The
/// session stops that recording cleanly at the batch's end, so the file it
/// leaves reads whole; only the batch's markers show the clip never reached
/// its stop, and the Render tab and take cleanup only have the disk. Keeps
/// whatever else the file says. A write that fails is logged by [`save`].
pub fn note_cut_by_batch_end(block_folder: &Path) {
    let state = read(block_folder).unwrap_or_default();
    if state.cut_by_batch_end {
        return;
    }
    save(
        block_folder,
        ObsTakeState {
            cut_by_batch_end: true,
            ..state
        },
    );
}

/// Keeps how long the game froze while OBS recorded the take in
/// `block_folder` (#2388), the longest time for several freezes. Only the
/// batch hears of a freeze, and the Render tab's take checks only have the
/// disk. A take that is gone (rendered and deleted during the batch) keeps
/// nothing, and a file that can't be read stays, as it keeps the take. A write
/// that fails is logged by [`save`].
pub fn note_frozen(block_folder: &Path, frozen: Duration) {
    if !block_folder.is_dir()
        || matches!(
            partial_at(block_folder),
            Some(Some(PartialTake::Unreadable))
        )
    {
        return;
    }
    let state = read(block_folder).unwrap_or_default();
    let frozen_ms = state.frozen_ms.max(Some(frozen.as_millis() as u64));
    save(block_folder, ObsTakeState { frozen_ms, ..state });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn only_a_lead_in_clearly_off_a_second_is_kept() {
        let obs = Instant::now();
        for lead in [760, 1010, 1240] {
            let clip = obs + Duration::from_millis(lead);
            assert_eq!(odd_lead_ms(obs, clip), None, "{lead} ms");
        }
        for lead in [0, 740, 1500, 21_000] {
            let clip = obs + Duration::from_millis(lead);
            assert_eq!(odd_lead_ms(obs, clip), Some(lead), "{lead} ms");
        }
    }

    #[test]
    fn an_odd_lead_in_is_read_from_the_block_and_its_take_folder() {
        let block = Scratch::new("obs_take_lead");
        let take = block.path().join("take0000");
        std::fs::create_dir_all(&take).unwrap();
        assert_eq!(read_for_take(&take), None);
        let short = ObsTakeState {
            lead_ms: Some(400),
            ..ObsTakeState::default()
        };
        save(block.path(), short);
        assert_eq!(read_for_take(block.path()), Some(short));
        assert_eq!(read_for_take(&take), Some(short));
        assert_eq!(partial_take(&take), None, "the clip itself is whole");
    }

    #[test]
    fn a_prompt_lead_in_is_kept_and_an_older_file_reads_as_not_prompt() {
        let block = Scratch::new("obs_take_lead_prompt");
        let prompt = ObsTakeState {
            lead_ms: Some(1600),
            lead_prompt: true,
            ..ObsTakeState::default()
        };
        save(block.path(), prompt);
        assert_eq!(read(block.path()), Some(prompt));
        // Written before `lead_prompt` was kept: the lead may count from the
        // ask, so it is not prompt.
        std::fs::write(block.path().join(FILE), br#"{"lead_ms":1600}"#).unwrap();
        assert_eq!(
            read(block.path()),
            Some(ObsTakeState {
                lead_ms: Some(1600),
                ..ObsTakeState::default()
            })
        );
    }

    #[test]
    fn a_recording_is_kept_until_it_stops_and_a_late_start_after() {
        let block = Scratch::new("obs_take_state");
        assert_eq!(read(block.path()), None);

        save(
            block.path(),
            ObsTakeState {
                recording: true,
                frozen_ms: None,
                started_late_ms: None,
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            },
        );
        assert_eq!(read(block.path()).map(|s| s.recording), Some(true));

        let late = ObsTakeState {
            recording: false,
            frozen_ms: None,
            started_late_ms: Some(605),
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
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
            frozen_ms: None,
            started_late_ms: late,
            salvaged,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: false,
            lead_ms: None,
            lead_prompt: false,
            ran_on_ms: None,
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
        // The batch's end cutting the clip (#2115): after a late start,
        // before a failed stop and a stop never seen, as Last Batch says it.
        let cut = |recording, late, salvaged| ObsTakeState {
            cut_by_batch_end: true,
            ..state(recording, late, salvaged)
        };
        assert_eq!(
            cut(false, None, false).partial(),
            Some(PartialTake::CutByBatchEnd)
        );
        assert_eq!(
            cut(true, None, true).partial(),
            Some(PartialTake::CutByBatchEnd)
        );
        assert_eq!(
            cut(false, Some(605), false).partial(),
            Some(PartialTake::StartedLate { ms: 605 })
        );
    }

    /// #2115: the clip the batch's end cut is written to its take, keeping
    /// what the file already says, once; a file older builds wrote (no
    /// field) reads as not cut.
    #[test]
    fn a_clip_the_batch_end_cut_is_written_to_its_take() {
        let scratch = Scratch::new("obs_take_state_note_cut");
        let block = scratch.path().join("b0");
        std::fs::create_dir_all(block.join("take0000")).unwrap();
        // The session's clean stop left no file: the take read whole.
        assert_eq!(partial_take(&block.join("take0000")), None);
        note_cut_by_batch_end(&block);
        assert_eq!(
            partial_take(&block.join("take0000")),
            Some(PartialTake::CutByBatchEnd)
        );

        let salvaged = scratch.path().join("b1");
        std::fs::create_dir_all(&salvaged).unwrap();
        let before = ObsTakeState {
            salvaged: true,
            ..ObsTakeState::default()
        };
        save(&salvaged, before);
        note_cut_by_batch_end(&salvaged);
        note_cut_by_batch_end(&salvaged);
        assert_eq!(
            read(&salvaged),
            Some(ObsTakeState {
                cut_by_batch_end: true,
                ..before
            })
        );

        std::fs::write(block.join(FILE), br#"{"recording":false,"salvaged":true}"#).unwrap();
        assert_eq!(read(&block).map(|s| s.cut_by_batch_end), Some(false));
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

    /// Review of #2114: a file that is there but can't be read keeps the
    /// take (cleanup keeps what it can't tell); no file and `{}` are whole.
    #[test]
    fn a_state_file_that_cannot_be_read_is_partial() {
        let scratch = Scratch::new("obs_take_state_unreadable");
        for (name, write) in [
            ("empty", Some(&b""[..])),
            ("garbage", Some(&b"\x00{not"[..])),
            ("dir", None),
        ] {
            let block = scratch.path().join(name);
            let take = block.join("take0000");
            std::fs::create_dir_all(&take).unwrap();
            match write {
                Some(bytes) => std::fs::write(block.join(FILE), bytes).unwrap(),
                // A folder named like the file can't be read as one.
                None => std::fs::create_dir_all(block.join(FILE)).unwrap(),
            }
            assert_eq!(
                partial_take(&block),
                Some(PartialTake::Unreadable),
                "{name}"
            );
            assert_eq!(partial_take(&take), Some(PartialTake::Unreadable), "{name}");
        }
        let whole = scratch.path().join("braces");
        std::fs::create_dir_all(whole.join("take0000")).unwrap();
        std::fs::write(whole.join(FILE), b"{}").unwrap();
        assert_eq!(partial_take(&whole.join("take0000")), None);
    }

    /// A write that fails half way leaves the state as it was: the take a
    /// late start marked stays marked for that.
    #[test]
    fn a_write_that_fails_leaves_the_old_state_whole() {
        let block = Scratch::new("obs_take_state_write_fails");
        let late = ObsTakeState {
            started_late_ms: Some(605),
            ..ObsTakeState::default()
        };
        save(block.path(), late);
        assert!(!block.path().join(FILE_PARTIAL).exists());
        // A folder with the partial's name: no file can be written there.
        std::fs::create_dir(block.path().join(FILE_PARTIAL)).unwrap();
        let salvaged = ObsTakeState {
            salvaged: true,
            ..late
        };
        save(block.path(), salvaged);
        assert_eq!(read(block.path()), Some(late));
    }

    /// An older state of a whole take doesn't stand for one the batch's end
    /// cut: that take isn't whole, whatever could be written.
    #[test]
    fn a_failed_write_never_leaves_a_cut_take_reading_whole() {
        let block = Scratch::new("obs_take_state_cut_write_fails");
        let odd_lead = ObsTakeState {
            lead_ms: Some(400),
            ..ObsTakeState::default()
        };
        save(block.path(), odd_lead);
        std::fs::create_dir(block.path().join(FILE_PARTIAL)).unwrap();
        // One that is whole keeps its older state.
        note_frozen(block.path(), Duration::from_secs(20));
        assert_eq!(read(block.path()), Some(odd_lead));
        note_cut_by_batch_end(block.path());
        assert_eq!(partial_take(block.path()), Some(PartialTake::Unreadable));
    }

    /// With no older state to keep, a take that isn't whole must not read as
    /// whole; one that is stays so.
    #[test]
    fn a_first_write_that_fails_never_makes_a_partial_take_read_whole() {
        let recording = ObsTakeState {
            recording: true,
            ..ObsTakeState::default()
        };
        let not_recorded = ObsTakeState {
            not_recorded: true,
            ..ObsTakeState::default()
        };
        let frozen = ObsTakeState {
            frozen_ms: Some(20_000),
            ..ObsTakeState::default()
        };
        let unreadable = Some(PartialTake::Unreadable);
        for (state, reads) in [
            (recording, unreadable),
            (not_recorded, unreadable),
            (frozen, None),
        ] {
            let block = Scratch::new("obs_take_state_first_write_fails");
            std::fs::create_dir(block.path().join(FILE_PARTIAL)).unwrap();
            save(block.path(), state);
            assert_eq!(partial_take(block.path()), reads, "{state:?}");
        }
    }

    /// #2388: the take keeps its longest freeze beside what the session
    /// wrote, and is still whole.
    #[test]
    fn a_game_freeze_is_kept_and_the_take_is_still_whole() {
        let block = Scratch::new("obs_take_state_frozen");
        for secs in [25, 40, 30] {
            note_frozen(block.path(), Duration::from_secs(secs));
        }
        let state = read(block.path()).unwrap();
        assert_eq!(state.frozen_ms, Some(40_000));
        assert_eq!(partial_take(block.path()), None);

        let salvaged = ObsTakeState {
            salvaged: true,
            ..ObsTakeState::default()
        };
        save(block.path(), salvaged);
        note_frozen(block.path(), Duration::from_secs(20));
        let both = ObsTakeState {
            frozen_ms: Some(20_000),
            ..salvaged
        };
        assert_eq!(read(block.path()), Some(both));

        // One that can't be read keeps the take: not written over.
        std::fs::write(block.path().join(FILE), b"").unwrap();
        note_frozen(block.path(), Duration::from_secs(20));
        assert_eq!(partial_take(block.path()), Some(PartialTake::Unreadable));

        // Rendered and deleted before the batch ended.
        let gone = block.path().join("gone");
        note_frozen(&gone, Duration::from_secs(20));
        assert!(!gone.exists());
    }

    /// Review of #2114: the batch's end writes a salvage it heard of when
    /// the session's own write failed, keeping a late start, once.
    #[test]
    fn a_salvage_heard_of_is_written_to_the_take() {
        let scratch = Scratch::new("obs_take_state_note_salvaged");
        let block = scratch.path().join("b0");
        std::fs::create_dir_all(block.join("take0000")).unwrap();
        note_salvaged(&block);
        assert_eq!(
            partial_take(&block.join("take0000")),
            Some(PartialTake::Salvaged)
        );
        let late = scratch.path().join("b1");
        std::fs::create_dir_all(&late).unwrap();
        save(
            &late,
            ObsTakeState {
                recording: true,
                frozen_ms: None,
                started_late_ms: Some(605),
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            },
        );
        note_salvaged(&late);
        note_salvaged(&late);
        assert_eq!(
            read(&late),
            Some(ObsTakeState {
                recording: false,
                frozen_ms: None,
                started_late_ms: Some(605),
                salvaged: true,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            })
        );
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
            serde_json::to_value(PartialTake::CutByBatchEnd).unwrap(),
            serde_json::json!({ "why": "cut_by_batch_end" })
        );
        assert_eq!(
            serde_json::to_value(PartialTake::CutByDemoEnd).unwrap(),
            serde_json::json!({ "why": "cut_by_demo_end" })
        );
        assert_eq!(
            serde_json::to_value(PartialTake::NotStopped).unwrap(),
            serde_json::json!({ "why": "not_stopped" })
        );
        assert_eq!(
            serde_json::to_value(PartialTake::Unreadable).unwrap(),
            serde_json::json!({ "why": "unreadable" })
        );
    }

    /// A reason this build doesn't know, saved in the recovery file by a newer
    /// one, is still a partial take and never makes the file unreadable.
    #[test]
    fn a_reason_from_a_newer_build_reads_as_partial() {
        for saved in [r#"{"why":"new_reason"}"#, r#"{"why":"new_reason","ms":5}"#] {
            let read: PartialTake = serde_json::from_str(saved).unwrap();
            assert_eq!(read, PartialTake::Other);
        }
        let again = serde_json::to_string(&PartialTake::Other).unwrap();
        assert_eq!(
            serde_json::from_str::<PartialTake>(&again).unwrap(),
            PartialTake::Other
        );
    }
}
