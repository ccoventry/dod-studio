//! What is said about an FFmpeg run that stood still (`hlcr/ffmpeg_stall.rs`),
//! and one that Studio can't end whole (`sys/child_job.rs`).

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
            Self::Segments => "The take and any finished segments are still on the disk",
            Self::Combine => "No video was saved, and the clips are as they were",
        }
    }

    /// What to do once the PC or FFmpeg is right again.
    fn next(self) -> &'static str {
        match self {
            Self::Render => "Retry the render",
            Self::Segments => "Retry the render to carry on from them",
            Self::Combine => "combine the clips again",
        }
    }

    /// The other way out than [`Work::next`], and what it costs: segments are
    /// kept for the FFmpeg that made them. Only a render's names the versions:
    /// a copy of whole clips doesn't reach the code in 8.1 that looks to blame.
    fn or_else(self) -> &'static str {
        match self {
            Self::Render => {
                ", or pick another FFmpeg in Configuration > Paths. In our tests only FFmpeg 8.1 has done this."
            }
            Self::Segments => {
                ". You can also pick another FFmpeg in Configuration > Paths, but Retry then starts this render from the beginning. In our tests only FFmpeg 8.1 has done this."
            }
            Self::Combine => ", or pick another FFmpeg in Configuration > Paths.",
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
pub fn stood_still(who: &str, still: &StoodStill, outcome: Outcome) -> String {
    let outcome = match outcome {
        Outcome::TryingAgain => "was ended; trying it once more",
        Outcome::StuckTwice => "was ended, as the try before it was; given up",
        Outcome::NotEnded => "could not be ended; given up",
    };
    format!(
        "{who}: FFmpeg stood still for {} s and {outcome}. Last frame: {}. While it was watched it used {:.2} s of CPU and read or wrote {} bytes.",
        still.quiet.as_secs(),
        still.last_frame.as_deref().unwrap_or("none"),
        still.cpu.as_secs_f64(),
        still.bytes
    )
}

/// Why there is no video, for the row or the Combine window: the second run
/// stood still too, or one could not be ended.
pub fn gave_up(work: Work, outcome: Outcome) -> String {
    let (kept, next) = (work.kept(), work.next());
    if outcome == Outcome::NotEnded {
        format!(
            "FFmpeg stopped responding and could not be ended. {kept}: restart the PC, then {next}."
        )
    } else {
        format!(
            "FFmpeg stopped responding twice and was ended. {kept}: {next}{}",
            work.or_else()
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

/// An FFmpeg got no job object shared with the programs it starts. `who` is
/// one of `messages::FFMPEG_*`, or a run's own name here for a render.
pub fn no_ffmpeg_family(who: impl Display, err: impl Display) -> String {
    format!(
        "{who}: Windows would not group this FFmpeg with the programs it starts ({err}); if it only starts another FFmpeg, as one from Chocolatey or Scoop does, stopping it may leave that one running"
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
            stood_still(&segment("7", 4), &still, Outcome::TryingAgain),
            "[render] job 7, segment 4: FFmpeg stood still for 331 s and was ended; trying it once more. Last frame: 812. While it was watched it used 0.04 s of CPU and read or wrote 600 bytes."
        );
        let given_up = stood_still("x", &still, Outcome::StuckTwice);
        assert!(given_up.contains("as the try before it was; given up"));
        assert!(stood_still("x", &still, Outcome::NotEnded).contains("could not be ended"));
    }

    #[test]
    fn giving_up_says_what_is_kept_and_what_to_do() {
        assert_eq!(
            gave_up(Work::Render, Outcome::StuckTwice),
            "FFmpeg stopped responding twice and was ended. The take is still on the disk: Retry the render, or pick another FFmpeg in Configuration > Paths. In our tests only FFmpeg 8.1 has done this."
        );
        assert_eq!(
            gave_up(Work::Segments, Outcome::StuckTwice),
            "FFmpeg stopped responding twice and was ended. The take and any finished segments are still on the disk: Retry the render to carry on from them. You can also pick another FFmpeg in Configuration > Paths, but Retry then starts this render from the beginning. In our tests only FFmpeg 8.1 has done this."
        );
        assert_eq!(
            gave_up(Work::Combine, Outcome::StuckTwice),
            "FFmpeg stopped responding twice and was ended. No video was saved, and the clips are as they were: combine the clips again, or pick another FFmpeg in Configuration > Paths."
        );
        assert!(gave_up(Work::Combine, Outcome::NotEnded).contains("restart the PC, then combine"));
    }
}
