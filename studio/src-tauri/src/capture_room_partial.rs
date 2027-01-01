//! Why Render While Capturing holds a settled take back instead of handing
//! it to the Render tab: it is partial, so it is never rendered (and so
//! never deleted) from here, nor learned from. The take check after the
//! batch names it too. Kept apart from `capture_room_manager`'s thread so
//! each reason is tested.

use std::path::Path;

use native::hlcr::take_length::ShortTake;
use native::hlcr::take_size::WrongSize;

/// The reason a settled take is held back, first match wins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum HeldBack {
    /// OBS started recording after the clip's first frame (#1109).
    StartedLate,
    /// OBS's stop failed at the clip's end and the take was salvaged
    /// (#2066): cut off where OBS's recording ended.
    ObsSalvaged,
    /// The take's video stops well before its audio (#1105).
    StoppedEarly(ShortTake),
    /// The game captured another picture size than asked for.
    WrongSize(WrongSize),
}

impl HeldBack {
    /// The activity-log line for clip `clip` (1-based) at `folder`.
    pub(crate) fn log_line(self, clip: usize, folder: &Path) -> String {
        use crate::messages::capture as m;
        match self {
            HeldBack::StartedLate => m::room_clip_started_late(clip, folder.display()),
            HeldBack::ObsSalvaged => m::room_clip_obs_salvaged(clip, folder.display()),
            HeldBack::StoppedEarly(s) => m::room_clip_stopped_early(clip, folder.display(), &s),
            HeldBack::WrongSize(s) => {
                crate::messages::capture_size::room_clip_wrong_size(clip, folder.display(), &s)
            }
        }
    }
}

/// Whether the settled take at `block_folder` is held back, and why.
/// `started_late` and `salvaged_reported` are what the batch heard from the
/// OBS session; a salvage is also read from the take's state file
/// (`obs::take_state`). Both are OBS mode's only: another mode's take is
/// never held back for them, whatever file its folder holds. `short` and
/// `wrong` are the take's own files' verdicts (`take_length::short_take`,
/// `take_size::wrong_size`).
pub(crate) fn held_back(
    capture_mode: &str,
    started_late: bool,
    salvaged_reported: bool,
    block_folder: &Path,
    short: Option<ShortTake>,
    wrong: Option<WrongSize>,
) -> Option<HeldBack> {
    let obs = capture_mode == native::patch::CaptureMode::Obs.to_str_id();
    if obs && started_late {
        return Some(HeldBack::StartedLate);
    }
    if obs && (salvaged_reported || native::obs::take_state::is_salvaged(block_folder)) {
        return Some(HeldBack::ObsSalvaged);
    }
    short
        .map(HeldBack::StoppedEarly)
        .or(wrong.map(HeldBack::WrongSize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::obs::take_state::{self, ObsTakeState};

    const SHORT: ShortTake = ShortTake {
        video_secs: 1.0,
        expected_secs: 5.0,
        against: native::hlcr::take_length::MeasuredAgainst::Sound,
    };

    fn salvaged_on_disk(block: &Path) {
        take_state::save(
            block,
            ObsTakeState {
                recording: false,
                frozen_ms: None,
                started_late_ms: None,
                salvaged: true,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            },
        );
    }

    #[test]
    fn a_whole_take_is_handed_over() {
        let scratch = Scratch::new("room_partial_whole");
        assert_eq!(
            held_back("obs", false, false, scratch.path(), None, None),
            None
        );
        assert_eq!(
            held_back("direct_to_video", false, false, scratch.path(), None, None),
            None
        );
    }

    /// #2066: a salvage the batch heard of holds the take back, with no
    /// state file (its write failed), and so does one only the file says.
    #[test]
    fn a_salvaged_obs_take_is_held_back_by_the_report_or_the_file() {
        let scratch = Scratch::new("room_partial_salvaged");
        assert_eq!(
            held_back("obs", false, true, scratch.path(), None, None),
            Some(HeldBack::ObsSalvaged)
        );
        salvaged_on_disk(scratch.path());
        assert_eq!(
            held_back("obs", false, false, scratch.path(), None, None),
            Some(HeldBack::ObsSalvaged)
        );
    }

    /// Review of #2109: a stray OBS state file never holds back another
    /// mode's take.
    #[test]
    fn another_modes_take_is_not_held_back_for_an_obs_state_file() {
        let scratch = Scratch::new("room_partial_mode");
        salvaged_on_disk(scratch.path());
        assert_eq!(
            held_back("direct_to_video", false, false, scratch.path(), None, None),
            None
        );
        assert_eq!(
            held_back(
                "direct_to_video",
                false,
                false,
                scratch.path(),
                Some(SHORT),
                None
            ),
            Some(HeldBack::StoppedEarly(SHORT))
        );
    }

    #[test]
    fn a_take_of_another_size_is_held_back() {
        let scratch = Scratch::new("room_partial_size");
        let wrong = WrongSize {
            asked: (854, 480),
            got: (640, 480),
        };
        let held = held_back(
            "direct_to_video",
            false,
            false,
            scratch.path(),
            None,
            Some(wrong),
        );
        assert_eq!(held, Some(HeldBack::WrongSize(wrong)));
        let line = held.unwrap().log_line(1, scratch.path());
        assert!(line.contains("640x480 instead of 854x480"), "{line}");
    }

    /// One reason per take, the late start first, as the take check gives.
    #[test]
    fn the_late_start_then_the_salvage_then_the_files_name_it() {
        let scratch = Scratch::new("room_partial_order");
        assert_eq!(
            held_back("obs", true, true, scratch.path(), Some(SHORT), None),
            Some(HeldBack::StartedLate)
        );
        assert_eq!(
            held_back("obs", false, true, scratch.path(), Some(SHORT), None),
            Some(HeldBack::ObsSalvaged)
        );
        assert_eq!(
            held_back("obs", false, false, scratch.path(), Some(SHORT), None),
            Some(HeldBack::StoppedEarly(SHORT))
        );
        let wrong = WrongSize {
            asked: (854, 480),
            got: (640, 480),
        };
        assert_eq!(
            held_back(
                "direct_to_video",
                false,
                false,
                scratch.path(),
                Some(SHORT),
                Some(wrong)
            ),
            Some(HeldBack::StoppedEarly(SHORT))
        );
        assert!(
            HeldBack::ObsSalvaged
                .log_line(2, scratch.path())
                .contains("Clip 2")
        );
    }
}
