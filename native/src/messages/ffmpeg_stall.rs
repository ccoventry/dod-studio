//! What is said about an FFmpeg run that stood still (`hlcr/ffmpeg_stall.rs`).

use std::fmt::Display;

use crate::hlcr::ffmpeg_stall::StoodStill;

/// What a run was for: what is kept when it is given up, and what to do then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// A render in one piece.
    Render,
    /// A segment, or the join of a render's segments (#1451).
    Segments,
    /// Combine Clips.
    Combine,
}

impl Work {
    fn kept(self) -> &'static str {
        match self {
            Self::Render => "The take is still on the disk",
            Self::Segments => "The take and its finished segments are still on the disk",
            Self::Combine => "No video was saved, and the clips are as they were",
        }
    }

    fn next(self) -> &'static str {
        match self {
            Self::Render => "Retry the render",
            Self::Segments => "Retry the render to carry on from them",
            Self::Combine => "combine the clips again",
        }
    }
}

/// What came of a run that stood still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Ended, and run once more.
    TryingAgain,
    /// Ended, as the run before it was: given up.
    StuckTwice,
    /// It can't be ended, so nothing else is run: given up.
    NotEnded,
}

/// Added when the FFmpeg is an 8.1.
fn fault_note(is_8_1: bool) -> &'static str {
    if is_8_1 {
        " This is FFmpeg 8.1, which has a known fault that can stop it at the end of a render; FFmpeg 9 has it fixed."
    } else {
        ""
    }
}

/// The start of the activity log line of a one-piece render's run.
pub fn render(job_id: impl Display) -> String {
    format!("[render] job {job_id}")
}

/// The same of segment `number`, counted from 1.
pub fn segment(job_id: impl Display, number: usize) -> String {
    format!("[render] job {job_id}, segment {number}")
}

/// The same of the join of a render's segments.
pub fn segment_join(job_id: impl Display) -> String {
    format!("[render] job {job_id}, joining the segments")
}

/// The same of Combine Clips' join.
pub const COMBINE: &str = "[combine] joining the clips";

/// The same of Combine Clips reading a clip from end to end.
pub fn clip_read(clip: impl Display) -> String {
    format!("[combine] reading {clip}")
}

/// The activity log's line on a run that stood still.
pub fn stood_still(who: &str, still: &StoodStill, outcome: Outcome, is_8_1: bool) -> String {
    let outcome = match outcome {
        Outcome::TryingAgain => "was ended; trying it once more",
        Outcome::StuckTwice => "was ended, as the try before it was; given up",
        Outcome::NotEnded => "could not be ended; given up",
    };
    format!(
        "{who}: FFmpeg stood still for {} s and {outcome}. Last frame: {}. While it was watched it used {:.2} s of CPU and read or wrote {} bytes.{}",
        still.quiet.as_secs(),
        still.last_frame.as_deref().unwrap_or("none"),
        still.cpu.as_secs_f64(),
        still.bytes,
        fault_note(is_8_1)
    )
}

/// Why there is no video, for the row or the Combine window: the second run
/// stood still too, or one could not be ended.
pub fn gave_up(work: Work, outcome: Outcome, is_8_1: bool) -> String {
    let (kept, next) = (work.kept(), work.next());
    let fault = fault_note(is_8_1);
    if outcome == Outcome::NotEnded {
        format!(
            "FFmpeg stopped responding and could not be ended. {kept}: restart the PC, then {next}.{fault}"
        )
    } else {
        format!(
            "FFmpeg stopped responding twice and was ended. {kept}: {next}, or pick another FFmpeg in Configuration > Paths.{fault}"
        )
    }
}

/// The Render tab row's speed cell while a run that stood still is tried
/// again, until its FFmpeg reports.
pub const TRYING_AGAIN: &str = "FFmpeg stopped responding, trying again";

/// A cancelled run's FFmpeg is still there: its unfinished file may be too.
pub fn cancelled_not_ended(who: &str) -> String {
    format!("{who}: cancelled, but its FFmpeg could not be ended; its unfinished file may be left")
}

/// Combine Clips gave up on an FFmpeg that didn't say what is in a clip.
pub fn clip_not_read_in_time(clip: impl Display, limit: std::time::Duration) -> String {
    format!(
        "FFmpeg gave no answer about {clip} in {} s and was stopped. Check that its drive answers, then try again",
        limit.as_secs()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_run_that_stood_still_is_logged_with_what_it_did() {
        let still = StoodStill {
            quiet: Duration::from_secs(331),
            last_frame: Some("812".to_string()),
            cpu: Duration::from_millis(40),
            bytes: 600,
            ended: true,
        };
        assert_eq!(
            stood_still(&segment("7", 4), &still, Outcome::TryingAgain, false),
            "[render] job 7, segment 4: FFmpeg stood still for 331 s and was ended; trying it once more. Last frame: 812. While it was watched it used 0.04 s of CPU and read or wrote 600 bytes."
        );
        let given_up = stood_still("x", &still, Outcome::StuckTwice, true);
        assert!(given_up.contains("as the try before it was; given up"));
        assert!(given_up.ends_with("FFmpeg 9 has it fixed."));
        assert!(stood_still("x", &still, Outcome::NotEnded, false).contains("could not be ended"));
    }

    #[test]
    fn giving_up_says_what_is_kept_and_what_to_do() {
        assert_eq!(
            gave_up(Work::Render, Outcome::StuckTwice, false),
            "FFmpeg stopped responding twice and was ended. The take is still on the disk: Retry the render, or pick another FFmpeg in Configuration > Paths."
        );
        let segments = gave_up(Work::Segments, Outcome::StuckTwice, true);
        assert!(segments.contains("finished segments are still on the disk"));
        assert!(segments.contains("This is FFmpeg 8.1"));
        assert!(
            gave_up(Work::Combine, Outcome::NotEnded, false)
                .contains("restart the PC, then combine")
        );
    }
}
