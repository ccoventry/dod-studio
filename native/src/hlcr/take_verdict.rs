//! One rule for when a take counts as Captured (#1674).
//!
//! **Captured means the take's file holds what the game recorded.** Whether
//! the game recorded what was planned is a separate warning
//! ([`TakeVerdict::plan_short`], the hook's Short verdict, #1401): a clip the
//! game played shorter than its plan still has a file that matches it.
//!
//! Per capture mode:
//! - **Frame sequence and direct-to-video:** the game started and stopped
//!   the clip; the video holds the hook's frame count to within
//!   [`FRAME_SLACK`] (#2077); `sound.wav` is finished and runs the hook's
//!   length to within [`TIME_SLACK_SECS`]. Without the hook's frame count
//!   (an older hook, a catch-up that only read the console markers) the
//!   video is held to its own sound, else to the plan, as `take_length`
//!   always has.
//! - **OBS:** the recording started on time, was not salvaged, was stopped,
//!   and runs the game's span through the plan's `video_secs` (which carries
//!   the lead-in OBS records ahead of the clip once a plan holds one, #2357)
//!   to within [`obs_slack_secs`], with an audio stream.
//! - **AGR:** the game started and stopped the clip, the `.agr` holds
//!   frames, and the sound is finished.
//! - **Cut short** (Cancel, the game closing, the drive gone, ...): never
//!   Captured.
//!
//! The sound and the hook's frames are both on the video's clock, so a clip
//! recorded with sped-up gaps between kills (#831) is measured in video
//! seconds (frames over the capture rate, or the plan's `video_secs` of the
//! game's span), never against the demo clock the span runs on.
//!
//! This is the judge alone: evidence in, verdict out, no disk reads. Reading
//! the evidence for a take and keeping the verdict are the plan's later
//! steps.

use crate::capture_engine::ClipSummary;
use crate::capture_engine::clip_verdict::{self, ClipFailure, ClipVerdict, ShortClip};
use crate::hlcr::take_length::{self, MeasuredAgainst, ShortTake};
use crate::hlcr::take_plan::TakePlan;

// The owner's choices (#1674's plan, section 5). Each is a pick waiting for
// the owner to confirm; change it here and the tests below say what moved.
//
// Tolerances kept from today's rules, which decide the verdict too but live
// with the rule they belong to: the hook's Short warning allows
// `clip_verdict::SHORT_TOLERANCE_SECS` short of the plan and
// `take_plan::KILL_MARGIN_SECS` around each kill; without the hook's frame
// count, the video is held to its sound or plan with `take_length`'s
// `SHORT_SHARE` / `SHORT_MIN_SECONDS`.

/// How many frames fewer than the hook counted a take's video may hold and
/// still be whole. HLAE's take moves by a frame run to run (`goldsrc-hooks`'
/// `clip_log::take_frames`, #2077), so one frame at either end is allowed.
pub const FRAME_SLACK: u64 = 2;

/// How many seconds short of the game's record a take's sound may run and
/// still be whole: a demo frame or two late at either end. That is the
/// hook's Short tolerance against the plan, so the two are one value and
/// move together.
pub const TIME_SLACK_SECS: f64 = clip_verdict::SHORT_TOLERANCE_SECS;

/// How far an OBS video may run short of (or past) what it should, as a
/// share of that length, and never less than [`OBS_SLACK_MIN_SECS`]. OBS
/// records on wall clock, starting on the clip's `AUDIO_SYNC` and stopping
/// on the `STOP_RECORD` echo, while the length it is held to is on the demo
/// clock: the lead-in alone measured σ ≈ 0.14 s, 0.866-1.194 s for 1.0 s
/// (`docs/obs_alternate_capture.md`), and OBS's stop latency comes on top.
/// So it is no tighter than the Render tab's own length slack
/// (`take_plan::length_mismatch`), and the batch never refuses a take the
/// Render tab calls fine. The owner's to confirm once it is measured on
/// real takes (#2387's test step).
pub const OBS_SLACK_SHARE: f64 = take_length::SHORT_SHARE;
/// The least [`OBS_SLACK_SHARE`] allows: the Render tab's `take_length::SHORT_MIN_SECONDS`.
pub const OBS_SLACK_MIN_SECS: f64 = take_length::SHORT_MIN_SECONDS;

/// The owner's picks today: every one keeps the take Captured.
pub const CHOICES: Choices = Choices {
    plan_short: Pick::Captured,
    no_sound: Pick::Captured,
    longer_file: Pick::Captured,
};

/// The owner's picks on takes whose file matches the game but something
/// else is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choices {
    /// A clip the game recorded shorter than planned (the hook's Short): its
    /// file matches what the game recorded, so Captured keeps it, with the
    /// warning.
    pub plan_short: Pick,
    /// A take with no sound because the game's sound export was off (#2300):
    /// Captured keeps it, with [`Note::NoSound`].
    pub no_sound: Pick,
    /// A file longer than the game's record: Captured keeps it, with
    /// [`Note::LongerThanGame`]; the Render tab warns about its length as it
    /// always has.
    pub longer_file: Pick,
}

/// What one of the owner's choices makes of a take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Captured,
    NotCaptured,
}

/// Everything already known about one take, gathered before judging.
#[derive(Debug, Clone, PartialEq)]
pub struct TakeEvidence {
    pub reach: Reach,
    /// What ended the batch while this clip recorded, if anything did.
    pub cut_short: Option<CutShortBy>,
    /// The hook's summary of the clip (#1221). `None` when the game said
    /// nothing about it. A catch-up that only read the console's
    /// `START_RECORD` / `STOP_RECORD` passes a summary with those markers
    /// and no frames or times.
    pub game: Option<ClipSummary>,
    /// The batch's plan for the take's block.
    pub plan: Option<TakePlan>,
    /// What the take's files hold, by capture mode.
    pub files: TakeFiles,
}

/// Whether the batch got to the take's clip. Not reached and skipped are
/// taken only when nothing shows the clip was reached: a take on disk, the
/// hook's summary, the batch's end cutting it, or an OBS recording that
/// failed to start, started late or was salvaged all show it was, as
/// `unreached_clips::shows_it_was_reached` counts today, and such a take is
/// judged on what it holds (a skipped demo's clip cut short keeps its
/// partial take).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Reached,
    /// The batch ended before this clip (#1434).
    NotReached,
    /// The game's batch skipped the clip's demo (#2025).
    SkippedByGame,
}

/// What ended a batch while a clip was recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutShortBy {
    Cancel,
    GameClosed,
    /// The batch stopped on an error with the game still up.
    Stopped,
    /// Render While Capturing stopped the batch for lack of room (#1685).
    Room,
    /// Studio closed while OBS recorded the clip (#20).
    StudioClosed,
    /// The capture drive went away mid-clip (#2014, #2029).
    DriveGone,
}

/// A length read off a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measure<T> {
    /// No such file.
    Missing,
    /// The file is there but its length can't be read.
    Unread,
    Known(T),
}

/// HLAE's `sound.wav` for the take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sound {
    /// No wav: the game's sound export was off (#2300), the one reason HLAE
    /// writes none.
    Off,
    /// The header's `data` size was never filled in: HLAE or the game ended
    /// mid-clip (`take_length::is_unfinished_take`).
    Unfinished,
    /// Finished, with its length in seconds when the header reads.
    Finished(Option<f64>),
}

/// What a take's files hold, in the take's capture mode.
#[derive(Debug, Clone, PartialEq)]
pub enum TakeFiles {
    FrameSequence(MovieFiles),
    DirectToVideo(MovieFiles),
    Obs(ObsFiles),
    Agr(AgrFiles),
}

/// A take HLAE recorded as a movie (frame sequence or direct-to-video).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovieFiles {
    /// The video's frames: the sequence's images, or the video file's.
    pub video: Measure<u64>,
    pub sound: Sound,
    /// The rate HLAE wrote the video at, frames a second.
    pub capture_fps: u32,
}

/// A take OBS recorded, and what Studio saw of its recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObsFiles {
    pub start: ObsStart,
    /// OBS's stop failed and the take is what it left (#2066).
    pub salvaged: bool,
    /// Studio saw OBS stop this recording.
    pub stopped: bool,
    /// The video's length in seconds.
    pub video: Measure<f64>,
    /// The video holds an audio stream.
    pub has_audio: bool,
}

/// How OBS's recording of a clip started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsStart {
    OnTime,
    /// This many ms after the clip's first frame (#1109).
    Late {
        ms: u64,
    },
    /// It did not start (#2271): nothing in the folder is the clip's.
    NotRecorded,
}

/// A take recorded with `mirv_agr` (#450). Its sound's length isn't
/// judged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgrFiles {
    pub agr: AgrFile,
    pub sound: Sound,
}

/// The take's `.agr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgrFile {
    Missing,
    /// Only `mirv_agr`'s header (`agr_take::AGR_HEADER_BYTES`): no frames.
    HeaderOnly,
    HasFrames,
}

/// The verdict on one take.
#[derive(Debug, Clone, PartialEq)]
pub struct TakeVerdict {
    pub outcome: Outcome,
    /// The game recorded the clip shorter than planned, or without one of
    /// its planned kills (the hook's Short, #1401). Set only on a Captured
    /// take: the warning that it may still be missing part of its highlight.
    pub plan_short: Option<ShortClip>,
}

/// Captured or not, and why.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Captured(Vec<Note>),
    NotCaptured(Refusal),
}

/// Something worth saying about a Captured take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    /// No sound: the game's sound export was off (#2300).
    NoSound,
    /// The file runs longer than the game recorded.
    LongerThanGame,
}

/// Why a take is not Captured: one reason per take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refusal {
    NotReached,
    SkippedByGame,
    /// Nothing but metadata in the take's folder.
    NothingOnDisk,
    CutShort(CutShortBy),
    /// The game never started, never stopped or wrote no frames (#1401).
    GameFailed(ClipFailure),
    /// HLAE's sound and no picture: its FFmpeg never started (#2082).
    NoVideo,
    /// The video holds more than [`FRAME_SLACK`] frames fewer than the hook
    /// counted.
    FewerFrames {
        file_frames: u64,
        game_frames: u32,
    },
    SoundUnfinished,
    /// The sound runs more than [`TIME_SLACK_SECS`] short of the game's
    /// record, both in video seconds.
    SoundShort {
        sound_secs: f64,
        game_secs: f64,
    },
    /// No hook frames to go by, and the video stops well before its sound or
    /// plan (#1105).
    VideoStopsEarly(ShortTake),
    ObsNotRecorded,
    ObsStartedLate {
        ms: u64,
    },
    ObsSalvaged,
    ObsNotStopped,
    ObsNoAudio,
    /// The video runs more than [`obs_slack_secs`] short of the game's span
    /// in video seconds, the plan's lead-in included.
    ObsVideoShort {
        video_secs: f64,
        expected_secs: f64,
    },
    /// The `.agr` holds no frames.
    AgrEmpty,
    /// Only when [`Choices::plan_short`] is [`Pick::NotCaptured`].
    ShorterThanPlanned(ShortClip),
    /// Only when [`Choices::no_sound`] is [`Pick::NotCaptured`].
    NoSound,
    /// Only when [`Choices::longer_file`] is [`Pick::NotCaptured`].
    LongerThanGame,
}

/// Which of Last Batch's groups a refusal falls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalKind {
    /// Something was recorded, but it isn't just what the game recorded
    /// and planned: part of it is missing (its sound included), or it runs
    /// past the game's record.
    Partial,
    /// Nothing usable was recorded.
    Failed,
    /// No take for a clip the batch reached.
    Missing,
    NotReached,
    Skipped,
}

impl Refusal {
    pub fn kind(self) -> RefusalKind {
        match self {
            Refusal::NotReached => RefusalKind::NotReached,
            Refusal::SkippedByGame => RefusalKind::Skipped,
            Refusal::NothingOnDisk | Refusal::ObsNotRecorded => RefusalKind::Missing,
            Refusal::GameFailed(_) | Refusal::NoVideo | Refusal::AgrEmpty => RefusalKind::Failed,
            Refusal::CutShort(_)
            | Refusal::FewerFrames { .. }
            | Refusal::SoundUnfinished
            | Refusal::SoundShort { .. }
            | Refusal::VideoStopsEarly(_)
            | Refusal::ObsStartedLate { .. }
            | Refusal::ObsSalvaged
            | Refusal::ObsNotStopped
            | Refusal::ObsNoAudio
            | Refusal::ObsVideoShort { .. }
            | Refusal::ShorterThanPlanned(_)
            | Refusal::NoSound
            | Refusal::LongerThanGame => RefusalKind::Partial,
        }
    }
}

impl TakeVerdict {
    pub fn is_captured(&self) -> bool {
        matches!(self.outcome, Outcome::Captured(_))
    }
}

impl TakeFiles {
    /// The rate the hook's frame count can be read at: the movie modes'.
    fn video_fps(&self) -> Option<f64> {
        match self {
            TakeFiles::FrameSequence(m) | TakeFiles::DirectToVideo(m) if m.capture_fps > 0 => {
                Some(f64::from(m.capture_fps))
            }
            _ => None,
        }
    }

    /// Nothing but metadata on disk.
    fn is_empty(&self) -> bool {
        match self {
            TakeFiles::FrameSequence(m) | TakeFiles::DirectToVideo(m) => {
                m.video == Measure::Missing && m.sound == Sound::Off
            }
            TakeFiles::Obs(o) => o.video == Measure::Missing,
            TakeFiles::Agr(a) => a.agr == AgrFile::Missing && a.sound == Sound::Off,
        }
    }
}

/// The verdict on the take `evidence` describes, with the owner's picks in
/// [`CHOICES`]. One reason per refusal, checked in today's order
/// (`take_state::partial`, Last Batch's): whether the batch got to it (only
/// when nothing shows it did), an OBS recording that never started, then one
/// that started late, the batch's end cutting it short (a take with nothing
/// on disk is missing, not cut), an OBS recording salvaged after its stop
/// failed, the game's own failure, an empty folder, then the mode's own
/// checks.
pub fn judge(evidence: &TakeEvidence) -> TakeVerdict {
    judge_with(evidence, &CHOICES)
}

/// [`judge`] with `choices` in place of the owner's picks.
pub fn judge_with(evidence: &TakeEvidence, choices: &Choices) -> TakeVerdict {
    let hook = evidence.game.as_ref().and_then(|game| {
        clip_verdict::judge(game, evidence.plan.as_ref(), evidence.files.video_fps())
    });
    let (failure, plan_short) = match hook {
        Some(ClipVerdict::Failed(failure)) => (Some(failure), None),
        Some(ClipVerdict::Short(short)) => (None, Some(short)),
        None => (None, None),
    };
    match refusal_or_notes(evidence, failure, plan_short, choices) {
        Ok(notes) => TakeVerdict {
            outcome: Outcome::Captured(notes),
            plan_short,
        },
        Err(refusal) => TakeVerdict {
            outcome: Outcome::NotCaptured(refusal),
            plan_short: None,
        },
    }
}

/// Whether anything shows the batch got to the clip, whatever its
/// [`Reach`] says.
fn shows_it_was_reached(evidence: &TakeEvidence) -> bool {
    let obs_started = matches!(
        &evidence.files,
        TakeFiles::Obs(obs) if obs.start != ObsStart::OnTime || obs.salvaged
    );
    !evidence.files.is_empty()
        || evidence.game.is_some()
        || evidence.cut_short.is_some()
        || obs_started
}

fn refusal_or_notes(
    evidence: &TakeEvidence,
    failure: Option<ClipFailure>,
    plan_short: Option<ShortClip>,
    choices: &Choices,
) -> Result<Vec<Note>, Refusal> {
    if !shows_it_was_reached(evidence) {
        match evidence.reach {
            Reach::NotReached => return Err(Refusal::NotReached),
            Reach::SkippedByGame => return Err(Refusal::SkippedByGame),
            Reach::Reached => {}
        }
    }
    let obs = match &evidence.files {
        TakeFiles::Obs(obs) => Some(obs),
        _ => None,
    };
    match obs.map(|obs| obs.start) {
        Some(ObsStart::NotRecorded) => return Err(Refusal::ObsNotRecorded),
        Some(ObsStart::Late { ms }) => return Err(Refusal::ObsStartedLate { ms }),
        Some(ObsStart::OnTime) | None => {}
    }
    let empty = evidence.files.is_empty();
    if let Some(by) = evidence.cut_short {
        return Err(if empty {
            Refusal::NothingOnDisk
        } else {
            Refusal::CutShort(by)
        });
    }
    if obs.is_some_and(|obs| obs.salvaged) {
        return Err(Refusal::ObsSalvaged);
    }
    if let Some(failure) = failure {
        return Err(Refusal::GameFailed(failure));
    }
    if empty {
        return Err(Refusal::NothingOnDisk);
    }
    let mut notes = Vec::new();
    let game = evidence.game.as_ref();
    let plan = evidence.plan.as_ref();
    match &evidence.files {
        TakeFiles::FrameSequence(movie) | TakeFiles::DirectToVideo(movie) => {
            check_movie(movie, game, plan, choices, &mut notes)?
        }
        TakeFiles::Obs(obs) => check_obs(obs, game, plan, choices, &mut notes)?,
        TakeFiles::Agr(agr) => check_agr(agr, choices, &mut notes)?,
    }
    if let Some(short) = plan_short {
        pick(
            choices.plan_short,
            None,
            Refusal::ShorterThanPlanned(short),
            &mut notes,
        )?;
    }
    Ok(notes)
}

/// Applies one of the owner's choices: Captured adds `note` (if any), Not
/// Captured refuses with `refusal`.
fn pick(
    choice: Pick,
    note: Option<Note>,
    refusal: Refusal,
    notes: &mut Vec<Note>,
) -> Result<(), Refusal> {
    match choice {
        Pick::Captured => {
            notes.extend(note);
            Ok(())
        }
        Pick::NotCaptured => Err(refusal),
    }
}

/// A file `longer` than the game's record, by more than the slack.
fn longer_file(longer: bool, choices: &Choices, notes: &mut Vec<Note>) -> Result<(), Refusal> {
    if !longer || notes.contains(&Note::LongerThanGame) {
        return Ok(());
    }
    pick(
        choices.longer_file,
        Some(Note::LongerThanGame),
        Refusal::LongerThanGame,
        notes,
    )
}

/// The game's span in video seconds: stop less start on the demo clock,
/// through the plan's `video_secs`, which takes off what its sped-up
/// stretches save and adds the lead-in an OBS plan holds (#2357), so the
/// lead is counted once, from the plan. Without a plan, the span alone.
/// `None` without both times, or with a stop no later than its start (a
/// patched demo's clock, #2227).
fn span_video_secs(game: &ClipSummary, plan: Option<&TakePlan>) -> Option<f64> {
    let span = game.stop? - game.start?;
    (span > 0.0 && span.is_finite()).then(|| plan.map_or(span, |plan| plan.video_secs(span)))
}

/// How far an OBS video may be off `expected_secs`: [`OBS_SLACK_SHARE`] of
/// it, and never less than [`OBS_SLACK_MIN_SECS`].
pub fn obs_slack_secs(expected_secs: f64) -> f64 {
    (expected_secs * OBS_SLACK_SHARE).max(OBS_SLACK_MIN_SECS)
}

fn check_movie(
    movie: &MovieFiles,
    game: Option<&ClipSummary>,
    plan: Option<&TakePlan>,
    choices: &Choices,
    notes: &mut Vec<Note>,
) -> Result<(), Refusal> {
    if movie.video == Measure::Missing {
        return Err(Refusal::NoVideo);
    }
    if movie.sound == Sound::Unfinished {
        return Err(Refusal::SoundUnfinished);
    }
    let fps = f64::from(movie.capture_fps);
    let game_frames = game.and_then(|g| g.frames);
    if let (Some(game_frames), Measure::Known(file_frames)) = (game_frames, movie.video) {
        if u64::from(game_frames) > file_frames + FRAME_SLACK {
            return Err(Refusal::FewerFrames {
                file_frames,
                game_frames,
            });
        }
        longer_file(
            file_frames > u64::from(game_frames) + FRAME_SLACK,
            choices,
            notes,
        )?;
    }
    // Without the hook's frames, its summary says nothing about the video:
    // it is held to its own sound, else the plan (#1105, #2300).
    if game_frames.is_none() {
        video_against_sound_or_plan(movie, plan)?;
    }
    let game_secs = match game_frames {
        Some(frames) if movie.capture_fps > 0 => Some(f64::from(frames) / fps),
        _ => game.and_then(|g| span_video_secs(g, plan)),
    };
    if let (Some(game_secs), Sound::Finished(Some(sound_secs))) = (game_secs, movie.sound) {
        if game_secs - sound_secs > TIME_SLACK_SECS {
            return Err(Refusal::SoundShort {
                sound_secs,
                game_secs,
            });
        }
        longer_file(sound_secs - game_secs > TIME_SLACK_SECS, choices, notes)?;
    }
    if movie.sound == Sound::Off {
        pick(
            choices.no_sound,
            Some(Note::NoSound),
            Refusal::NoSound,
            notes,
        )?;
    }
    Ok(())
}

/// With nothing from the game to measure by: the video against its own
/// sound, else against the plan, with `take_length`'s slack (#1105, #2300).
/// A sound whose header can't be read, or an unread video, isn't judged.
fn video_against_sound_or_plan(movie: &MovieFiles, plan: Option<&TakePlan>) -> Result<(), Refusal> {
    let Measure::Known(frames) = movie.video else {
        return Ok(());
    };
    if movie.capture_fps == 0 {
        return Ok(());
    }
    let (expected_secs, against) = match (movie.sound, plan) {
        (Sound::Finished(Some(secs)), _) => (secs, MeasuredAgainst::Sound),
        (Sound::Off, Some(plan)) => (plan.video_length_secs(), MeasuredAgainst::Plan),
        _ => return Ok(()),
    };
    let video_secs = frames as f64 / f64::from(movie.capture_fps);
    if take_length::is_short(video_secs, expected_secs) {
        return Err(Refusal::VideoStopsEarly(ShortTake {
            video_secs,
            expected_secs,
            against,
        }));
    }
    Ok(())
}

/// An OBS take that started on time and wasn't salvaged (checked before the
/// batch's end and the game's failure).
fn check_obs(
    obs: &ObsFiles,
    game: Option<&ClipSummary>,
    plan: Option<&TakePlan>,
    choices: &Choices,
    notes: &mut Vec<Note>,
) -> Result<(), Refusal> {
    if !obs.stopped {
        return Err(Refusal::ObsNotStopped);
    }
    if !obs.has_audio {
        return Err(Refusal::ObsNoAudio);
    }
    // No span (a patched demo's clock, #2227, or no summary): the length
    // isn't judged here, as before #1674; the Render tab still checks it.
    let expected = game.and_then(|g| span_video_secs(g, plan));
    if let (Measure::Known(video_secs), Some(expected_secs)) = (obs.video, expected) {
        let slack = obs_slack_secs(expected_secs);
        if expected_secs - video_secs > slack {
            return Err(Refusal::ObsVideoShort {
                video_secs,
                expected_secs,
            });
        }
        longer_file(video_secs - expected_secs > slack, choices, notes)?;
    }
    Ok(())
}

fn check_agr(agr: &AgrFiles, choices: &Choices, notes: &mut Vec<Note>) -> Result<(), Refusal> {
    if agr.agr != AgrFile::HasFrames {
        return Err(Refusal::AgrEmpty);
    }
    match agr.sound {
        Sound::Unfinished => Err(Refusal::SoundUnfinished),
        Sound::Off => pick(
            choices.no_sound,
            Some(Note::NoSound),
            Refusal::NoSound,
            notes,
        ),
        Sound::Finished(_) => Ok(()),
    }
}

#[cfg(test)]
#[path = "take_verdict_tests.rs"]
mod tests;
