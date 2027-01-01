// messages/take_verdict.rs
// Why a take is not Captured (`hlcr/take_verdict.rs`, #1674): one plain line
// per refusal, with the numbers it was refused on, for wherever a clip's
// status shows (the owner's condition, Dec 25: a clip never shows as not
// Captured without its reason). And what couldn't be read of a take Studio
// can't tell about (`hlcr/take_evidence.rs`), a line each too. Worded like the
// Capture tab's take statuses (`studio/src/strings/capture.js`, `STATUS` and
// its neighbours). Each line has no closing full stop, so a caller can put it
// in a cell or a sentence.

use crate::capture_engine::clip_verdict::{ClipFailure, ShortClip};
use crate::hlcr::take_evidence::Unread;
use crate::hlcr::take_length::{MeasuredAgainst, ShortTake};
use crate::hlcr::take_verdict::{CutShortBy, Longer, Refusal};

/// The line that says why a take with `refusal` isn't Captured.
pub fn not_captured(refusal: Refusal) -> String {
    match refusal {
        Refusal::NotReached => "The batch ended before it reached this clip".to_string(),
        Refusal::SkippedByGame => "The game skipped this clip's demo".to_string(),
        Refusal::NothingOnDisk => "Nothing was recorded for this clip".to_string(),
        Refusal::CutShort(by) => cut_short(by).to_string(),
        Refusal::GameFailed(failure) => game_failed(failure).to_string(),
        Refusal::NoVideo => {
            "The take has sound but no video: HLAE's FFmpeg never started, check HLAE's ffmpeg.ini path"
                .to_string()
        }
        Refusal::EmptyVideo => "The video holds no frames".to_string(),
        Refusal::FewerFrames {
            file_frames,
            game_frames,
        } => {
            let game = u64::from(game_frames);
            format!(
                "The video has {}, {} fewer than the {game} the game recorded",
                frames(file_frames),
                game.saturating_sub(file_frames)
            )
        }
        Refusal::SoundUnfinished => {
            "The sound file was never finished: HLAE or the game stopped mid-clip".to_string()
        }
        Refusal::SoundShort {
            sound_secs,
            game_secs,
        } => shorter("The sound", &GAME, sound_secs, game_secs),
        Refusal::VideoStopsEarly(short) => video_stops_early(short),
        Refusal::ObsNotRecorded => "OBS never started recording this clip".to_string(),
        Refusal::ObsStartedLate { ms } => format!(
            "OBS started recording {ms} ms after the clip began, so its opening is missing"
        ),
        Refusal::ObsSalvaged => {
            "OBS's stop failed at the clip's end, so the take may be cut off".to_string()
        }
        Refusal::ObsNotStopped => {
            "Studio never saw OBS stop this recording, so it may not be the whole clip".to_string()
        }
        Refusal::ObsNoAudio => "The OBS file has no sound".to_string(),
        Refusal::ObsVideoShort {
            video_secs,
            expected_secs,
            lead_secs,
        } => shorter("The OBS file", &obs(lead_secs), video_secs, expected_secs),
        Refusal::AgrEmpty => "The .agr file holds no frames".to_string(),
        Refusal::ShorterThanPlanned(short) => shorter_than_planned(short),
        Refusal::NoSound => "The take has no sound: the game's sound export was off".to_string(),
        Refusal::LongerThanGame(longer) => longer_than_game(longer),
    }
}

/// Why an OBS video's length can't be read when FFmpeg ran and found none.
pub const NO_VIDEO_LENGTH: &str = "FFmpeg found no video with a length in it";

/// Why a take HLAE recorded can't have its frames counted: HLAE writes AVIs.
pub const NOT_AN_AVI: &str = "it isn't an AVI, the only video whose frames Studio counts";

/// Why a take's folder can't be read when a folder above it is a link whose
/// target isn't there.
pub const DEAD_LINK: &str = "a folder link on the way to it leads nowhere";

/// The line that says what couldn't be read of a take.
pub fn unread(what: &Unread) -> String {
    match what {
        Unread::DriveGone => "The drive this take was captured to isn't there".to_string(),
        Unread::Folder(why) => format!("The take's folder can't be read: {why}"),
        Unread::UnknownFiles => {
            "The take's folder holds files, but none that Studio knows as a take".to_string()
        }
        Unread::TakeRecord => "Studio's own record of this take can't be read".to_string(),
        Unread::WhoseRender => {
            "The take has only its sound left, and it isn't known whether its video was rendered"
                .to_string()
        }
        Unread::ObsState => {
            "Studio's own note of how OBS recorded this clip can't be read".to_string()
        }
        Unread::Stream(name) => {
            format!("The take's {name} folder holds no video that Studio can read")
        }
        Unread::Video { stream, why } => {
            format!("The length of the video in the take's {stream} folder can't be read: {why}")
        }
        Unread::SoundLength => "The sound file's length can't be read".to_string(),
        Unread::Agr(why) => format!("The .agr file can't be read: {why}"),
        Unread::CaptureRate => {
            "The rate this take was captured at isn't known, so its length can't be checked"
                .to_string()
        }
    }
}

fn cut_short(by: CutShortBy) -> &'static str {
    match by {
        CutShortBy::Cancel => {
            "Cancel stopped the batch while this clip recorded, so the take stops early"
        }
        CutShortBy::GameClosed => {
            "The game closed while this clip recorded, so the take stops early"
        }
        CutShortBy::Stopped => {
            "The batch stopped while this clip recorded, so the take stops early"
        }
        CutShortBy::Room => {
            "The batch stopped for lack of room while this clip recorded, so the take stops early"
        }
        CutShortBy::StudioClosed => {
            "DoD Studio closed while OBS recorded this clip, so the take may stop early"
        }
        CutShortBy::DriveGone => {
            "The capture drive went away while this clip recorded, so the take stops early"
        }
    }
}

fn game_failed(failure: ClipFailure) -> &'static str {
    match failure {
        ClipFailure::NoStart => "The game never started recording this clip",
        ClipFailure::NoStop => "The game never stopped recording this clip",
        ClipFailure::NoFrames => "The game recorded no frames for this clip",
    }
}

fn video_stops_early(short: ShortTake) -> String {
    let ShortTake {
        video_secs,
        expected_secs,
        against,
    } = short;
    let by = gap(expected_secs - video_secs);
    let lengths = of(video_secs, expected_secs);
    match against {
        MeasuredAgainst::Sound => format!("The video stops {by} before its sound ends: {lengths}"),
        MeasuredAgainst::Plan => format!("The video is {by} shorter than planned: {lengths}"),
    }
}

fn shorter_than_planned(short: ShortClip) -> String {
    let ShortClip {
        recorded_secs,
        planned_secs,
        kills_outside,
    } = short;
    let lengths = of(recorded_secs, planned_secs);
    if kills_outside > 0 {
        let kills = if kills_outside == 1 {
            "1 planned kill".to_string()
        } else {
            format!("{kills_outside} planned kills")
        };
        format!("The game's recording leaves out {kills}: {lengths} planned")
    } else {
        format!(
            "The game recorded {} less than planned: {lengths}",
            gap(planned_secs - recorded_secs)
        )
    }
}

fn longer_than_game(longer: Longer) -> String {
    match longer {
        Longer::Frames {
            file_frames,
            game_frames,
        } => {
            let game = u64::from(game_frames);
            format!(
                "The video has {}, {} more than the {game} the game recorded",
                frames(file_frames),
                file_frames.saturating_sub(game)
            )
        }
        Longer::Sound {
            sound_secs,
            game_secs,
        } => longer_by("The sound", &GAME, sound_secs, game_secs),
        Longer::ObsVideo {
            video_secs,
            expected_secs,
            lead_secs,
        } => longer_by("The OBS file", &obs(lead_secs), video_secs, expected_secs),
    }
}

/// What a file's length was held to, in a reason line's words.
struct Against {
    /// After "shorter than" or "longer than".
    than: &'static str,
    /// After the two lengths, with its leading space, or empty.
    held_to: &'static str,
}

/// HLAE's sound: held to the game's own record.
const GAME: Against = Against {
    than: "what the game recorded",
    held_to: "",
};

/// An OBS file: held to the clip and the lead-in OBS records before it
/// (`TakePlan::video_secs`, #2357), so the second length isn't the game's.
/// The bracket names the lead-in only when the take has one.
fn obs(lead_secs: f64) -> Against {
    Against {
        than: "it should be",
        held_to: if lead_secs > 0.0 {
            " (the clip and OBS's lead-in)"
        } else {
            ""
        },
    }
}

/// "`what` is 2.48 s shorter than what the game recorded: 8.56 s of 11.04 s".
fn shorter(what: &str, against: &Against, file_secs: f64, expected_secs: f64) -> String {
    format!(
        "{what} is {} shorter than {}: {}{}",
        gap(expected_secs - file_secs),
        against.than,
        of(file_secs, expected_secs),
        against.held_to
    )
}

/// "`what` is 2.50 s longer than what the game recorded: 13.54 s against 11.04 s".
fn longer_by(what: &str, against: &Against, file_secs: f64, expected_secs: f64) -> String {
    format!(
        "{what} is {} longer than {}: {} against {}{}",
        gap(file_secs - expected_secs),
        against.than,
        secs(file_secs),
        secs(expected_secs),
        against.held_to
    )
}

/// "8.56 s of 11.04 s".
fn of(part_secs: f64, whole_secs: f64) -> String {
    format!("{} of {}", secs(part_secs), secs(whole_secs))
}

/// A length, to a hundredth of a second, as the Capture tab's "short"
/// status gives it.
fn secs(secs: f64) -> String {
    format!("{secs:.2} s")
}

/// How far apart two lengths are: to a hundredth of a second, rounded up
/// (away from the slack) from the whole millisecond the verdict compares
/// (`take_verdict::past`), so a gap refused on the slacks `past` compares
/// never reads as within the slack: 0.503 s short reads 0.51 s, not 0.50 s.
fn gap(secs: f64) -> String {
    let ms = (secs * 1000.0).round();
    format!("{:.2} s", (ms / 10.0).ceil() / 100.0)
}

/// "1 frame", "997 frames".
fn frames(n: u64) -> String {
    if n == 1 {
        "1 frame".to_string()
    } else {
        format!("{n} frames")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_obs_file_short_of_the_game_gives_both_lengths_and_the_gap() {
        assert_eq!(
            not_captured(Refusal::ObsVideoShort {
                video_secs: 8.56,
                expected_secs: 11.04,
                lead_secs: 1.0
            }),
            "The OBS file is 2.48 s shorter than it should be: 8.56 s of 11.04 s \
             (the clip and OBS's lead-in)"
        );
    }

    #[test]
    fn a_gap_under_a_second_reads_to_a_hundredth() {
        assert_eq!(
            not_captured(Refusal::ObsVideoShort {
                video_secs: 9.49,
                expected_secs: 10.0,
                lead_secs: 1.0
            }),
            "The OBS file is 0.51 s shorter than it should be: 9.49 s of 10.00 s \
             (the clip and OBS's lead-in)"
        );
    }

    #[test]
    fn a_refused_gap_never_reads_as_the_slack_it_was_refused_on() {
        // Rounded up from the millisecond: 0.503 s short is past the 0.5 s
        // slack, and 2.01 s over is past the 2 s note, at every length.
        assert_eq!(
            not_captured(Refusal::ObsVideoShort {
                video_secs: 9.497,
                expected_secs: 10.0,
                lead_secs: 1.0
            }),
            "The OBS file is 0.51 s shorter than it should be: 9.50 s of 10.00 s \
             (the clip and OBS's lead-in)"
        );
        assert_eq!(
            not_captured(Refusal::LongerThanGame(Longer::ObsVideo {
                video_secs: 12.04,
                expected_secs: 10.0,
                lead_secs: 1.0
            })),
            "The OBS file is 2.04 s longer than it should be: 12.04 s against 10.00 s \
             (the clip and OBS's lead-in)"
        );
        assert_eq!(
            not_captured(Refusal::VideoStopsEarly(ShortTake {
                video_secs: 26.96,
                expected_secs: 30.0,
                against: MeasuredAgainst::Sound,
            })),
            "The video stops 3.04 s before its sound ends: 26.96 s of 30.00 s"
        );
    }

    #[test]
    fn a_gap_that_subtracts_a_hair_over_a_hundredth_reads_as_that_hundredth() {
        // 10.26 - 10.0 and 11.04 - 8.56 aren't the decimals they look like;
        // to the millisecond they are, and neither is rounded up past it.
        assert_eq!(gap(0.26 + 1e-12), "0.26 s");
        assert_eq!(gap(2.48 - 1e-12), "2.48 s");
        assert_eq!(gap(0.501), "0.51 s");
        assert_eq!(gap(0.5), "0.50 s");
    }

    #[test]
    fn every_refusal_has_its_line() {
        let cases: Vec<(Refusal, &str)> = vec![
            (
                Refusal::NotReached,
                "The batch ended before it reached this clip",
            ),
            (Refusal::SkippedByGame, "The game skipped this clip's demo"),
            (Refusal::NothingOnDisk, "Nothing was recorded for this clip"),
            (
                Refusal::NoVideo,
                "The take has sound but no video: HLAE's FFmpeg never started, check HLAE's ffmpeg.ini path",
            ),
            (
                Refusal::FewerFrames {
                    file_frames: 997,
                    game_frames: 1000,
                },
                "The video has 997 frames, 3 fewer than the 1000 the game recorded",
            ),
            (
                Refusal::SoundUnfinished,
                "The sound file was never finished: HLAE or the game stopped mid-clip",
            ),
            (
                Refusal::SoundShort {
                    sound_secs: 9.74,
                    game_secs: 10.0,
                },
                "The sound is 0.26 s shorter than what the game recorded: 9.74 s of 10.00 s",
            ),
            (
                Refusal::VideoStopsEarly(ShortTake {
                    video_secs: 5.0,
                    expected_secs: 10.0,
                    against: MeasuredAgainst::Sound,
                }),
                "The video stops 5.00 s before its sound ends: 5.00 s of 10.00 s",
            ),
            (
                Refusal::VideoStopsEarly(ShortTake {
                    video_secs: 5.0,
                    expected_secs: 10.0,
                    against: MeasuredAgainst::Plan,
                }),
                "The video is 5.00 s shorter than planned: 5.00 s of 10.00 s",
            ),
            (
                Refusal::ObsNotRecorded,
                "OBS never started recording this clip",
            ),
            (
                Refusal::ObsStartedLate { ms: 120 },
                "OBS started recording 120 ms after the clip began, so its opening is missing",
            ),
            (
                Refusal::ObsSalvaged,
                "OBS's stop failed at the clip's end, so the take may be cut off",
            ),
            (
                Refusal::ObsNotStopped,
                "Studio never saw OBS stop this recording, so it may not be the whole clip",
            ),
            (Refusal::ObsNoAudio, "The OBS file has no sound"),
            (Refusal::AgrEmpty, "The .agr file holds no frames"),
            (
                Refusal::ShorterThanPlanned(ShortClip {
                    recorded_secs: 10.0,
                    planned_secs: 12.0,
                    kills_outside: 0,
                }),
                "The game recorded 2.00 s less than planned: 10.00 s of 12.00 s",
            ),
            (
                Refusal::ShorterThanPlanned(ShortClip {
                    recorded_secs: 10.0,
                    planned_secs: 12.0,
                    kills_outside: 1,
                }),
                "The game's recording leaves out 1 planned kill: 10.00 s of 12.00 s planned",
            ),
            (
                Refusal::ShorterThanPlanned(ShortClip {
                    recorded_secs: 10.0,
                    planned_secs: 12.0,
                    kills_outside: 2,
                }),
                "The game's recording leaves out 2 planned kills: 10.00 s of 12.00 s planned",
            ),
            (
                Refusal::NoSound,
                "The take has no sound: the game's sound export was off",
            ),
            (
                Refusal::LongerThanGame(Longer::Frames {
                    file_frames: 1003,
                    game_frames: 1000,
                }),
                "The video has 1003 frames, 3 more than the 1000 the game recorded",
            ),
            (
                Refusal::LongerThanGame(Longer::Sound {
                    sound_secs: 10.26,
                    game_secs: 10.0,
                }),
                "The sound is 0.26 s longer than what the game recorded: 10.26 s against 10.00 s",
            ),
            (
                Refusal::LongerThanGame(Longer::ObsVideo {
                    video_secs: 12.01,
                    expected_secs: 10.0,
                    lead_secs: 1.0,
                }),
                "The OBS file is 2.01 s longer than it should be: 12.01 s against 10.00 s \
                 (the clip and OBS's lead-in)",
            ),
            (
                Refusal::LongerThanGame(Longer::ObsVideo {
                    video_secs: 12.01,
                    expected_secs: 10.0,
                    lead_secs: 0.0,
                }),
                "The OBS file is 2.01 s longer than it should be: 12.01 s against 10.00 s",
            ),
        ];
        for (refusal, line) in cases {
            assert_eq!(not_captured(refusal), line, "{refusal:?}");
        }
    }

    #[test]
    fn every_way_a_clip_is_cut_short_has_its_line() {
        for (by, line) in [
            (
                CutShortBy::Cancel,
                "Cancel stopped the batch while this clip recorded, so the take stops early",
            ),
            (
                CutShortBy::GameClosed,
                "The game closed while this clip recorded, so the take stops early",
            ),
            (
                CutShortBy::Stopped,
                "The batch stopped while this clip recorded, so the take stops early",
            ),
            (
                CutShortBy::Room,
                "The batch stopped for lack of room while this clip recorded, so the take stops early",
            ),
            (
                CutShortBy::StudioClosed,
                "DoD Studio closed while OBS recorded this clip, so the take may stop early",
            ),
            (
                CutShortBy::DriveGone,
                "The capture drive went away while this clip recorded, so the take stops early",
            ),
        ] {
            assert_eq!(not_captured(Refusal::CutShort(by)), line);
        }
    }

    #[test]
    fn every_way_the_game_fails_a_clip_has_its_line() {
        for (failure, line) in [
            (
                ClipFailure::NoStart,
                "The game never started recording this clip",
            ),
            (
                ClipFailure::NoStop,
                "The game never stopped recording this clip",
            ),
            (
                ClipFailure::NoFrames,
                "The game recorded no frames for this clip",
            ),
        ] {
            assert_eq!(not_captured(Refusal::GameFailed(failure)), line);
        }
    }

    #[test]
    fn one_frame_reads_as_one_frame() {
        assert_eq!(
            not_captured(Refusal::FewerFrames {
                file_frames: 1,
                game_frames: 4
            }),
            "The video has 1 frame, 3 fewer than the 4 the game recorded"
        );
    }

    #[test]
    fn everything_that_can_go_unread_has_its_own_line() {
        let why = || "Access is denied.".to_string();
        let lines: Vec<String> = [
            Unread::DriveGone,
            Unread::Folder(why()),
            Unread::UnknownFiles,
            Unread::TakeRecord,
            Unread::WhoseRender,
            Unread::ObsState,
            Unread::Stream("hudcolor".to_string()),
            Unread::Video {
                stream: "hudalpha".to_string(),
                why: why(),
            },
            Unread::SoundLength,
            Unread::Agr(why()),
            Unread::CaptureRate,
        ]
        .iter()
        .map(unread)
        .collect();
        assert_eq!(
            lines,
            [
                "The drive this take was captured to isn't there",
                "The take's folder can't be read: Access is denied.",
                "The take's folder holds files, but none that Studio knows as a take",
                "Studio's own record of this take can't be read",
                "The take has only its sound left, and it isn't known whether its video was rendered",
                "Studio's own note of how OBS recorded this clip can't be read",
                "The take's hudcolor folder holds no video that Studio can read",
                "The length of the video in the take's hudalpha folder can't be read: Access is denied.",
                "The sound file's length can't be read",
                "The .agr file can't be read: Access is denied.",
                "The rate this take was captured at isn't known, so its length can't be checked",
            ]
        );
    }
}
