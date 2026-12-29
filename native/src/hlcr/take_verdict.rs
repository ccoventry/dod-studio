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
//!   to within [`OBS_SHORT_SLACK_SECS`] on the short side, with an audio
//!   stream. Past it on the long side the take stays Captured, with
//!   [`Note::LongerThanGame`] once it runs more than [`OBS_LONGER_NOTE_SECS`]
//!   over. When Studio's record of the start shows OBS started inside the
//!   lead-in ([`ObsFiles::lead_ms`]), the file is held to the lead it can
//!   have recorded instead of the plan's, and never to less than the clip
//!   itself ([`obs_lead_secs`]): the clip is whole, only part of its lead-in
//!   is missing ([`Note::ShortLeadIn`]). When it shows a longer lead and
//!   OBS's word came promptly ([`ObsFiles::lead_prompt`]), the file is held
//!   to that longer lead, so the clip's end can't be short by it.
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
//! This is the judge alone: evidence in, verdict out, no disk reads.
//! `take_evidence` reads the evidence off a take's files; keeping the verdict
//! is one of the plan's later steps. Each refusal carries the numbers it was
//! refused on, and [`TakeVerdict::not_captured_reason`] turns it into the
//! plain line that says why (`messages::take_verdict`): the owner's condition
//! (Dec 25) is that a clip never shows as not Captured without it.

use crate::capture_engine::ClipSummary;
use crate::capture_engine::clip_verdict::{self, ClipFailure, ClipVerdict, ShortClip};
use crate::hlcr::take_length::{self, MeasuredAgainst, ShortTake};
use crate::hlcr::take_plan::TakePlan;

// The owner's choices (#1674's plan, section 5). The OBS slacks
// ([`OBS_SHORT_SLACK_SECS`], [`OBS_LONGER_NOTE_SECS`]) and keeping a longer
// OBS file Captured were confirmed by the owner on Dec 25; the rest are
// picks waiting for the owner to confirm. Change one here and the tests
// below say what moved.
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

/// How many seconds short of what it should run an OBS video may be and
/// still be Captured: a flat half second, whatever the clip's length. The
/// owner's call (Dec 25), replacing a tenth of the length with this as its
/// least. OBS records on wall clock, starting on the clip's `AUDIO_SYNC` and
/// stopping on the `STOP_RECORD` echo, while the length it is held to is on
/// the demo clock: the lead-in alone measured σ ≈ 0.14 s, 0.866-1.194 s for
/// 1.0 s (`docs/obs_alternate_capture.md`), and OBS's stop latency comes on
/// top. On a clip longer than 5 s this is tighter than the Render tab's own
/// length slack (`take_length::SHORT_SHARE`, `take_plan::length_mismatch`):
/// the owner chose that on the condition that Studio always says why such a
/// clip isn't counted, with both lengths ([`Refusal::ObsVideoShort`],
/// [`TakeVerdict::not_captured_reason`]). A start inside the lead-in takes
/// what OBS missed of the lead off what it should run, never any of the
/// clip ([`obs_lead_secs`], the owner, Dec 26).
pub const OBS_SHORT_SLACK_SECS: f64 = 0.5;

/// How many seconds past what it should run an OBS video may be before its
/// Captured verdict carries [`Note::LongerThanGame`]. The owner's call
/// (Dec 25): the PC run's longest good take ran 0.977 s over, so only a file
/// more than this much longer is worth a note. A longer file stays Captured
/// either way ([`Choices::longer_file`]).
pub const OBS_LONGER_NOTE_SECS: f64 = 2.0;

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
    /// The file's length in seconds: its longest track's, sound included, as
    /// FFmpeg gives it and the Render tab's length check reads it.
    pub video: Measure<f64>,
    /// The video holds an audio stream.
    pub has_audio: bool,
    /// The most OBS can have recorded ahead of the clip's first frame, in
    /// ms, as Studio's record of the start keeps it
    /// (`obs::take_state::ObsTakeState::lead_ms`): saved only when clearly
    /// off the second a clip is given. A bound, not what the file holds:
    /// after a slow start it counts from the ask and can be seconds over.
    /// `None` for an ordinary lead-in, or a take from before it was kept.
    pub lead_ms: Option<u64>,
    /// OBS's word that it records came promptly, so `lead_ms` counts from
    /// it (`obs::take_state::ObsTakeState::lead_prompt`): the file holds
    /// about that much ahead of the clip. `false` without `lead_ms`, or for a
    /// take from before it was kept.
    pub lead_prompt: bool,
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
    /// The file runs longer than the game recorded: past the slack, which
    /// for an OBS file is [`OBS_LONGER_NOTE_SECS`].
    LongerThanGame,
    /// OBS started inside the clip's lead-in, so the file holds at most
    /// `lead_ms` of it where the plan has more ([`obs_lead_secs`]): the
    /// clip is whole, its kills come that much earlier in the video.
    ShortLeadIn { lead_ms: u64 },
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
    /// The video is there and holds no frames at all: HLAE's FFmpeg never
    /// wrote one, or never closed the file. Whatever else is known, or isn't,
    /// it is not the clip.
    EmptyVideo,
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
    /// The video runs more than [`OBS_SHORT_SLACK_SECS`] short of the game's
    /// span in video seconds, the lead-in included ([`obs_lead_secs`]: the
    /// plan's, or less when OBS started inside it).
    ObsVideoShort {
        video_secs: f64,
        expected_secs: f64,
        /// The lead-in `expected_secs` holds; 0 for none.
        lead_secs: f64,
    },
    /// The `.agr` holds no frames.
    AgrEmpty,
    /// Only when [`Choices::plan_short`] is [`Pick::NotCaptured`].
    ShorterThanPlanned(ShortClip),
    /// Only when [`Choices::no_sound`] is [`Pick::NotCaptured`].
    NoSound,
    /// Only when [`Choices::longer_file`] is [`Pick::NotCaptured`].
    LongerThanGame(Longer),
}

/// What ran longer than the game recorded, and by how much: the numbers a
/// [`Refusal::LongerThanGame`] was refused on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Longer {
    /// The video holds more than [`FRAME_SLACK`] frames more than the hook
    /// counted.
    Frames { file_frames: u64, game_frames: u32 },
    /// The sound runs more than [`TIME_SLACK_SECS`] past the game's record,
    /// both in video seconds.
    Sound { sound_secs: f64, game_secs: f64 },
    /// An OBS video runs more than [`OBS_LONGER_NOTE_SECS`] past the game's
    /// span in video seconds, the plan's lead-in included (`lead_secs`, 0 for
    /// none).
    ObsVideo {
        video_secs: f64,
        expected_secs: f64,
        lead_secs: f64,
    },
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
            Refusal::GameFailed(_) | Refusal::NoVideo | Refusal::EmptyVideo | Refusal::AgrEmpty => {
                RefusalKind::Failed
            }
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
            | Refusal::LongerThanGame(_) => RefusalKind::Partial,
        }
    }

    /// Why the take isn't Captured, as one plain line with the numbers it
    /// was refused on (`messages::take_verdict::not_captured`).
    pub fn reason(self) -> String {
        crate::messages::take_verdict::not_captured(self)
    }
}

impl TakeVerdict {
    pub fn is_captured(&self) -> bool {
        matches!(self.outcome, Outcome::Captured(_))
    }

    /// The line that says why the take isn't Captured ([`Refusal::reason`]),
    /// or `None` for a Captured take. Wherever a clip shows as not Captured,
    /// this line shows with it (the owner's condition, Dec 25).
    pub fn not_captured_reason(&self) -> Option<String> {
        match self.outcome {
            Outcome::NotCaptured(refusal) => Some(refusal.reason()),
            Outcome::Captured(_) => None,
        }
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

/// A file longer than the game's record by more than the slack, when
/// `longer` holds by how much.
fn longer_file(
    longer: Option<Longer>,
    choices: &Choices,
    notes: &mut Vec<Note>,
) -> Result<(), Refusal> {
    let Some(longer) = longer else {
        return Ok(());
    };
    if notes.contains(&Note::LongerThanGame) {
        return Ok(());
    }
    pick(
        choices.longer_file,
        Some(Note::LongerThanGame),
        Refusal::LongerThanGame(longer),
        notes,
    )
}

/// Whether `gap_secs` runs past `slack_secs`, compared in whole
/// milliseconds. Both lengths come from demo times or file headers, so a gap
/// exactly at the slack (0.53 s of a 1.03 s span) rarely subtracts to the
/// decimal it looks like; to the millisecond, a take at the slack is judged as
/// at it, and its reason line can't show a refused gap as the slack itself.
fn past(gap_secs: f64, slack_secs: f64) -> bool {
    (gap_secs * 1000.0).round() > (slack_secs * 1000.0).round()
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
    if movie.video == Measure::Known(0) {
        return Err(Refusal::EmptyVideo);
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
        let longer =
            (file_frames > u64::from(game_frames) + FRAME_SLACK).then_some(Longer::Frames {
                file_frames,
                game_frames,
            });
        longer_file(longer, choices, notes)?;
    }
    // Without the hook's frames, its summary says nothing about the video:
    // it is held to its own sound, else the plan (#1105, #2300).
    if game_frames.is_none() {
        video_against_sound_or_plan(movie, plan)?;
    }
    let game_secs = match game_frames {
        Some(frames) if movie.capture_fps > 0 => Some(f64::from(frames) / fps),
        _ => {
            // HLAE holds each sped-up stretch a moment past its planned end, so
            // a take with several runs short of the plan by more than the slack.
            let recorded = plan.map(|plan| plan.as_recorded_at(fps));
            game.and_then(|g| span_video_secs(g, recorded.as_ref()))
        }
    };
    if let (Some(game_secs), Sound::Finished(Some(sound_secs))) = (game_secs, movie.sound) {
        if past(game_secs - sound_secs, TIME_SLACK_SECS) {
            return Err(Refusal::SoundShort {
                sound_secs,
                game_secs,
            });
        }
        let longer = past(sound_secs - game_secs, TIME_SLACK_SECS).then_some(Longer::Sound {
            sound_secs,
            game_secs,
        });
        longer_file(longer, choices, notes)?;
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
    let planned_lead_secs = plan.and_then(|p| p.lead_secs).unwrap_or(0.0);
    let lead_secs = obs_lead_secs(planned_lead_secs, obs.lead_ms, obs.lead_prompt);
    // The plan's `video_secs` counts the plan's lead: the lead OBS can have
    // recorded takes its place.
    let expected = game
        .and_then(|g| span_video_secs(g, plan))
        .map(|secs| secs - planned_lead_secs + lead_secs);
    if let (Measure::Known(video_secs), Some(expected_secs)) = (obs.video, expected) {
        if past(expected_secs - video_secs, OBS_SHORT_SLACK_SECS) {
            return Err(Refusal::ObsVideoShort {
                video_secs,
                expected_secs,
                lead_secs,
            });
        }
        let longer =
            past(video_secs - expected_secs, OBS_LONGER_NOTE_SECS).then_some(Longer::ObsVideo {
                video_secs,
                expected_secs,
                lead_secs,
            });
        longer_file(longer, choices, notes)?;
        // Only a record of the start shortens the lead (`obs_lead_secs`).
        if lead_secs < planned_lead_secs
            && let Some(lead_ms) = obs.lead_ms
        {
            notes.push(Note::ShortLeadIn { lead_ms });
        }
    }
    Ok(())
}

/// The lead-in an OBS file is held to: the plan's, or what Studio's record
/// of the start shows OBS can have recorded instead (#1674, the owner,
/// Dec 26: a clip that only lost part of its lead-in is Captured, but the
/// highlight itself is never cut).
///
/// What the record says: OBS's file can't start before Studio asks for it
/// (`ObsClient::start_record`, on the clip's `AUDIO_SYNC` or later when OBS
/// was still finishing the last clip), so the most it can hold ahead of the
/// clip's first frame is that first frame's time less the ask. Studio keeps
/// it as `lead_ms` from the earliest OBS can have started
/// (`obs::client::RecordStarted::earliest`), which is the moment OBS said it
/// records when that came within `RECORD_START_PROMPT` of the ask: up to
/// that much later than the ask, so it is added back, and so is the ms
/// `lead_ms` is truncated by, so the bound is never lenient. The clip's
/// first frame is read a few ms after it happened, which only makes
/// `lead_ms` larger. So the file holds at most this much ahead of the clip,
/// and everything after it is the clip.
///
/// Whenever a record exists and a lead is planned, the lead is held to no
/// less than the 0.5 s slack ([`OBS_SHORT_SLACK_SECS`]), so the file must
/// hold at least the clip's own span: the slack is for the lead-in's
/// spread, which a record takes away, so it never reaches into the clip. A
/// file that holds the clip from its first frame to its last passes; one
/// that is short of the clip itself is refused, however small `lead_ms` or
/// the plan's lead is (a plan's lead under the slack, as on a clip near its
/// demo's start, is lifted to it).
///
/// - **A shorter lead than the plan's:** the file is held to it, with that
///   floor.
/// - **A longer lead, with OBS's word prompt** (`lead_prompt`: the game
///   waited on a late go-ahead while OBS recorded): the file holds about
///   `lead_ms` ahead of the clip, so it is held to that, with the slack as
///   an on-time file has. Held to the plan's lead instead, the clip's end
///   could be short by the extra lead, unseen.
/// - **A longer lead without that** (OBS's word came late, as on a retried
///   start, so `lead_ms` counts from the ask and can overstate the lead by
///   as long as OBS took to start, which can be seconds; or a record from
///   before `lead_prompt` was kept): the plan's lead stands, as before,
///   with that floor. Measured on one take of 2026-12-25: 10,985 ms kept,
///   in a file that ran only 0.48 s longer than its clip. The clip's end
///   may then be short by up to the extra lead, unseen; and a file whose
///   lead-in OBS did lose part of is refused past the slack, since nothing
///   shows that it was the start.
/// - **No record** (an ordinary start), or no lead planned: the plan's lead.
///   A start after the first frame is [`ObsStart::Late`] and refused before
///   this.
fn obs_lead_secs(planned_lead_secs: f64, lead_ms: Option<u64>, lead_prompt: bool) -> f64 {
    let Some(ms) = lead_ms else {
        return planned_lead_secs;
    };
    if planned_lead_secs <= 0.0 {
        return planned_lead_secs;
    }
    let read_late_secs = crate::obs::client::RECORD_START_PROMPT.as_secs_f64();
    let most_secs = ms.saturating_add(1) as f64 / 1000.0 + read_late_secs;
    let lead = if most_secs < planned_lead_secs || lead_prompt {
        most_secs
    } else {
        planned_lead_secs
    };
    lead.max(OBS_SHORT_SLACK_SECS)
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
