//! What a take on disk holds, read once, for the one rule on when a take
//! counts as Captured (`take_verdict`, #1674).
//!
//! [`gather`] reads the take's files and puts them together with what its
//! batch heard ([`Heard`]) into the rule's [`TakeEvidence`];
//! [`Gathered::answer`] is the rule's word on it. It only reads: it never
//! writes, moves or deletes anything, and it waits for nothing, so the caller
//! calls it once the take's files are closed: until HLAE's FFmpeg closes an
//! AVI, it reads as 0 frames, or past 1 GiB as fewer than it holds
//! (`scanner::avi_is_whole` tells).
//!
//! **What can't be read is never guessed.** A drive that isn't there, a folder
//! or a file that can't be opened, an OBS state file that doesn't parse, files
//! in a layout Studio doesn't know: none of them says the take is bad, and
//! none may pass for a check that went well, or for "nothing was recorded".
//! Each is kept as an [`Unread`], and the evidence holds what the rule passes
//! over in its place (`Measure::Unread`, a sound with no known length). So the
//! rule only refuses a take on something that was read, and a take that
//! nothing refuses while something went unread answers
//! [`Answer::CantTell`], not Captured.
//!
//! **A take Render While Capturing rendered and deleted** (#861) leaves only
//! its render history. It has nothing left to read, and the verdict it had
//! when it was rendered stands: [`Gathered::RenderedAndDeleted`]. So does that
//! of a newest take rendered and deleted beside an older one that stayed, and
//! of a take whose video was rendered and removed while its sound stayed.
//!
//! Where the files are, by mode, under the block folder:
//! - **Frame sequence, direct-to-video:** `take0000/<stream>/` with frames or
//!   an AVI, and `take0000/sound.wav`. HLAE writes each stream with an FFmpeg
//!   of its own, so the shortest stream is the take's length: a HUD stream
//!   that stopped alone is a part of the take that is missing. When HLAE
//!   numbered more than one `take*` folder, the newest that holds any file is
//!   the take: it is the one the hook's last summary is about.
//! - **OBS:** `take0000/all/video.<ext>`, its sound inside, and what Studio
//!   saw of the recording in the block folder (`obs::take_state`).
//! - **AGR:** the `.agr` in the block folder, and its sound in `take0000`, or
//!   beside the `.agr` once `agr_take::place_take_sound` moved it.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::agr_take;
use super::scanner;
use super::take_frames;
use super::take_length;
use super::take_listing::{BlockFolder, Disk, StreamHolds, TakeListing, has_extension, look_at};
use super::take_meta::{self, RenderAttempt, RenderOutcome, SessionMeta};
use super::take_plan::{self, TakePlan};
use super::take_record;
use super::take_recorded;
use super::take_settings::CaptureSettings;
use super::take_verdict::{
    self, AgrFile, AgrFiles, CutShortBy, Measure, MovieFiles, ObsFiles, ObsStart, Reach, Sound,
    TakeEvidence, TakeFiles, TakeVerdict,
};
use crate::capture_engine::ClipSummary;
use crate::obs::take_state::{self, ObsTakeState};
use crate::patch::CaptureMode;

/// A take to read: where it is, how it was captured, and what is known of it
/// besides its files.
#[derive(Debug, Clone)]
pub struct TakeToRead<'a> {
    /// The block folder the batch planned the take into (`<session>/<block>`).
    pub block_folder: &'a Path,
    pub mode: CaptureMode,
    /// The rate HLAE wrote a movie at (`mirv_movie_fps`); 0 or less when it
    /// isn't known.
    pub capture_fps: i32,
    /// The batch's plan for the take's block.
    pub plan: Option<&'a TakePlan>,
    /// What the batch captured with. An OBS plan from before its lead-in was
    /// recorded gets the one these say it had (`take_plan::with_old_obs_lead`,
    /// #2357).
    pub settings: Option<&'a CaptureSettings>,
    pub heard: Heard,
}

/// What a batch heard about a clip while it ran, or a catch-up worked out
/// since.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub reach: Reach,
    /// What ended the batch while this clip recorded, if anything did.
    pub cut_short: Option<CutShortBy>,
    /// The hook's summary of the clip (#1221).
    pub game: Option<ClipSummary>,
    pub obs: ObsHeard,
}

impl Default for Heard {
    /// Nothing: a clip the batch got to, with no word on it.
    fn default() -> Self {
        Self {
            reach: Reach::Reached,
            cut_short: None,
            game: None,
            obs: ObsHeard::default(),
        }
    }
}

impl Heard {
    /// Whether the batch says it never got to the clip, and nothing it heard
    /// says otherwise (`take_verdict::Reach`).
    fn never_reached(&self) -> bool {
        self.reach != Reach::Reached
            && self.cut_short.is_none()
            && self.game.is_none()
            && self.obs == ObsHeard::default()
    }
}

/// What the OBS session told the batch about a clip. The session writes the
/// same into the take's state file, but the fault that failed OBS can fail
/// that write too, so either one saying it is enough.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObsHeard {
    /// Studio saw OBS stop this recording. The state file says "recording"
    /// until its last write clears that, and that write can fail alone.
    pub stopped: bool,
    /// OBS's recording of the clip did not start (#2271).
    pub not_recorded: bool,
    /// OBS started this many ms after the clip's first frame (#1109).
    pub started_late_ms: Option<u64>,
    /// OBS's stop failed, and the take is what it left (#2066).
    pub salvaged: bool,
}

/// What an OBS video's own header says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoReport {
    /// The file's length: its longest track's, sound included.
    pub secs: f64,
    pub has_audio: bool,
}

/// Reads an OBS video's header, or says why it couldn't
/// ([`probe_obs_video`]).
pub type ProbeVideo<'a> = &'a mut dyn FnMut(&Path) -> Result<VideoReport, String>;

/// Something the rule asks about a take that couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// The drive the take was captured to isn't there (unplugged, offline).
    DriveGone,
    /// The take's folder, or one in it, can't be listed.
    Folder(String),
    /// The folder holds files, but no take Studio knows the shape of.
    UnknownFiles,
    /// `dodstudio_take.json`, or the partial a crash left of it, is there and
    /// can't be read, and no picture is: the take may have been rendered and
    /// deleted, or never recorded.
    TakeRecord,
    /// Only the sound is left, and the record lists a finished render that may
    /// be another take's, or of an older recording that was here before.
    WhoseRender,
    /// `dodstudio_obs_take.json` is there and can't be read, so whether OBS
    /// started late or was stopped isn't known.
    ObsState,
    /// The stream of this name, beside others that read, holds no video or
    /// frame sequence Studio can read, or nothing at all.
    Stream(String),
    /// The video of this stream is there and its length can't be read.
    Video { stream: String, why: String },
    /// The sound file is there and its length can't be read.
    SoundLength,
    /// The `.agr` is there and can't be looked at.
    Agr(String),
    /// The rate the video was written at isn't known, and the game didn't
    /// count its frames: its length in seconds can't be worked out.
    CaptureRate,
}

impl Unread {
    /// What couldn't be read, as one plain line
    /// (`messages::take_verdict::unread`).
    pub fn reason(&self) -> String {
        crate::messages::take_verdict::unread(self)
    }
}

/// What [`gather`] found.
#[derive(Debug, Clone, PartialEq)]
pub enum Gathered {
    Take(Box<TakeOnDisk>),
    /// Rendered while its batch ran and deleted after (#861): nothing is left
    /// to read, and the verdict it had then stands. With the capture drive
    /// gone this goes by the record Studio keeps just before it deletes a
    /// take, so the delete itself may have failed: never save it over a
    /// verdict read from the files.
    RenderedAndDeleted,
}

/// A take's evidence, and what is missing from it.
#[derive(Debug, Clone, PartialEq)]
pub struct TakeOnDisk {
    pub evidence: TakeEvidence,
    /// Empty when everything the rule asks about was read.
    pub unread: Vec<Unread>,
}

/// The rule's word on a take.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Captured, with everything read; or not Captured, for a reason that was
    /// read, whatever else wasn't.
    Judged(TakeVerdict),
    /// Nothing that was read refuses the take, but not everything was:
    /// Captured would be a guess. Never empty.
    CantTell(Vec<Unread>),
    /// See [`Gathered::RenderedAndDeleted`].
    RenderedAndDeleted,
}

impl Gathered {
    pub fn answer(&self) -> Answer {
        let Gathered::Take(take) = self else {
            return Answer::RenderedAndDeleted;
        };
        let verdict = take_verdict::judge(&take.evidence);
        if verdict.is_captured() && !take.unread.is_empty() {
            Answer::CantTell(take.unread.clone())
        } else {
            Answer::Judged(verdict)
        }
    }
}

/// Reads `take`'s files and puts them together with what its batch heard.
/// `probe` reads an OBS video's header; no other mode's take calls it. Reads
/// the disk (a listing of every folder, file headers), so never on the
/// window's thread.
pub fn gather(take: &TakeToRead, probe: ProbeVideo) -> Gathered {
    gather_from(take, look_at(take.block_folder, &Disk::real()), probe)
}

/// An OBS video's length and whether it has sound, from `ffmpeg -i`'s report
/// on it.
pub async fn probe_obs_video(
    ffmpeg: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<VideoReport, String> {
    let report = take_frames::report_with_length(ffmpeg, video, cancel)
        .await?
        .ok_or(crate::messages::take_verdict::NO_VIDEO_LENGTH)?;
    Ok(VideoReport {
        secs: report.duration_secs,
        has_audio: report.audio_codec.is_some(),
    })
}

/// What there is of the take to read.
enum Found {
    /// Nothing was recorded.
    Nothing,
    Files(TakeListing),
    /// It couldn't be looked at, which `unread` already says.
    Unknown,
}

fn gather_from(take: &TakeToRead, folder: BlockFolder, probe: ProbeVideo) -> Gathered {
    let mut unread = Vec::new();
    let folder_was_read = matches!(folder, BlockFolder::Empty | BlockFolder::HoldsFiles(_));
    let mut found = match folder {
        BlockFolder::HoldsFiles(listing) => {
            match picture_gone(take, &listing) {
                PictureGone::Rendered => return Gathered::RenderedAndDeleted,
                PictureGone::Untold(why) => unread.push(why),
                PictureGone::No => {}
            }
            Found::Files(listing)
        }
        BlockFolder::Empty => match rendered_from_here(take.block_folder) {
            Ok(true) => return Gathered::RenderedAndDeleted,
            Ok(false) => Found::Nothing,
            Err(TakeRecordUnread) => {
                unread.push(Unread::TakeRecord);
                Found::Unknown
            }
        },
        BlockFolder::DriveGone => {
            // Kept in app data as Studio sets out to remove the whole folder
            // (#1527), so it needs no drive.
            if take_record::read(take.block_folder).is_some_and(|record| was_rendered(&record)) {
                return Gathered::RenderedAndDeleted;
            }
            unread.push(Unread::DriveGone);
            Found::Unknown
        }
        BlockFolder::Unreadable(why) => {
            unread.push(Unread::Folder(why));
            Found::Unknown
        }
    };
    if !folder_was_read && take.heard.never_reached() {
        // Nobody can look, and nobody needs to: the batch ended before it.
        unread.clear();
        found = Found::Nothing;
    }
    let mut cut_by_batch_end = false;
    let files = match take.mode {
        CaptureMode::FrameSequence => {
            TakeFiles::FrameSequence(read_movie(take, &found, &mut unread))
        }
        CaptureMode::DirectToVideo => {
            TakeFiles::DirectToVideo(read_movie(take, &found, &mut unread))
        }
        CaptureMode::Obs => {
            let state = if folder_was_read {
                read_obs_state(take.block_folder, &mut unread)
            } else {
                None
            };
            cut_by_batch_end = state.is_some_and(|state| state.cut_by_batch_end);
            TakeFiles::Obs(read_obs(take, &found, state, probe, &mut unread))
        }
        CaptureMode::Agr => TakeFiles::Agr(read_agr(&found, &mut unread)),
    };
    Gathered::Take(Box::new(TakeOnDisk {
        evidence: TakeEvidence {
            reach: take.heard.reach,
            // The state file only says that the batch's end cut the clip, not
            // what ended it.
            cut_short: take
                .heard
                .cut_short
                .or(cut_by_batch_end.then_some(CutShortBy::Stopped)),
            game: take.heard.game.clone(),
            plan: take.plan.cloned().map(|plan| match take.settings {
                Some(settings) => {
                    take_plan::with_old_obs_lead(plan, &settings.mode, f64::from(settings.before))
                }
                None => plan,
            }),
            files,
        },
        unread,
    }))
}

/// The take's record is there and can't be read, so it can't say.
struct TakeRecordUnread;

/// Whether the take that is gone from `block` was rendered first (#861): its
/// record, in the folder or kept in app data (#1527), lists a finished render.
fn rendered_from_here(block: &Path) -> Result<bool, TakeRecordUnread> {
    Ok(read_record(block)?.is_some_and(|record| was_rendered(&record)))
}

/// Whether the newest take's picture was rendered and is gone, with files
/// still in its block folder.
enum PictureGone {
    /// It is there, or was never rendered.
    No,
    Rendered,
    /// It is gone, and this keeps from telling whether it was rendered.
    Untold(Unread),
}

/// The newest take's picture is gone in two ways. HLAE numbered that take
/// after the newest one `listing` still holds: an older take beside it (a
/// render of its own that failed, a stub with only sound) stays, and is not
/// the take the batch heard of. Or the take is the newest there, with only its
/// sound left. An AGR take has no picture, and an OBS take's sound is in its
/// video, so the second is a movie's alone.
fn picture_gone(take: &TakeToRead, listing: &TakeListing) -> PictureGone {
    let record = read_record(take.block_folder);
    if let Ok(Some(record)) = &record {
        let mut finished = record.renders.iter().filter(|render| is_finished(render));
        let gone = |name: &str| listing.is_gone_newer_take(name);
        if finished.any(|render| render.take.as_deref().is_some_and(gone)) {
            return PictureGone::Rendered;
        }
    }
    let newest = listing.newest_take();
    let is_movie = matches!(
        take.mode,
        CaptureMode::FrameSequence | CaptureMode::DirectToVideo
    );
    if !is_movie || !listing.holds_only_sound(newest) {
        return PictureGone::No;
    }
    match record {
        Ok(Some(_)) => rendered_all_but_the_sound(newest),
        Ok(None) => PictureGone::No,
        Err(TakeRecordUnread) => PictureGone::Untold(Unread::TakeRecord),
    }
}

/// Whether the take in `take_folder`, with only its sound left, was rendered:
/// by a finished render that is the take's own (`take_meta::read_take_history`)
/// and started once the sound was there; one whose video names no take is its
/// own while no other take is beside it. A finished render that may be another
/// take's, or from before the sound, tells nothing either way.
fn rendered_all_but_the_sound(take_folder: &Path) -> PictureGone {
    let history = take_meta::read_take_history(take_folder);
    let sound_written = take_recorded::recorded_unix_ms(take_folder);
    let mut own = history.own.iter().filter(|render| is_finished(render));
    if own.any(|render| take_recorded::may_have_rendered_what_is_gone(render, sound_written)) {
        return PictureGone::Rendered;
    }
    if history
        .own
        .iter()
        .chain(&history.uncertain)
        .any(is_finished)
    {
        return PictureGone::Untold(Unread::WhoseRender);
    }
    PictureGone::No
}

/// The block's take record, in the folder or kept in app data.
fn read_record(block: &Path) -> Result<Option<SessionMeta>, TakeRecordUnread> {
    match take_meta::with_file_lock(|| take_meta::read_exact(&[block])) {
        Ok(Some(record)) => Ok(Some(record)),
        Ok(None) => match take_record::read_checked(block) {
            Ok(Some(record)) => Ok(Some(record)),
            // `read_exact` passes over a cut-off partial with no file beside it.
            Ok(None) if block.join(take_meta::TAKE_FILE_PARTIAL).exists() => Err(TakeRecordUnread),
            Ok(None) => Ok(None),
            Err(_) => Err(TakeRecordUnread),
        },
        Err(_) => Err(TakeRecordUnread),
    }
}

fn was_rendered(record: &SessionMeta) -> bool {
    record.renders.iter().any(is_finished)
}

fn is_finished(render: &RenderAttempt) -> bool {
    render.outcome == RenderOutcome::Finished
}

fn read_movie(take: &TakeToRead, found: &Found, unread: &mut Vec<Unread>) -> MovieFiles {
    let capture_fps = u32::try_from(take.capture_fps).unwrap_or(0);
    let files = |video, sound| MovieFiles {
        video,
        sound,
        capture_fps,
    };
    let listing = match found {
        Found::Nothing => return files(Measure::Missing, Sound::Off),
        Found::Unknown => return files(Measure::Unread, Sound::Finished(None)),
        Found::Files(listing) => listing,
    };
    let counted_by_game = take.heard.game.as_ref().is_some_and(|g| g.frames.is_some());
    if capture_fps == 0 && !counted_by_game {
        unread.push(Unread::CaptureRate);
    }
    let folder = listing.newest_take();
    let video = read_streams(listing, folder, unread);
    let sound = match read_sound(listing, folder, unread) {
        // Files Studio doesn't know may be the sound too.
        Sound::Off if unread.contains(&Unread::UnknownFiles) => Sound::Finished(None),
        sound => sound,
    };
    files(video, sound)
}

/// The frames of the shortest stream in `folder`. Unread when none can be
/// counted; one that can't be, beside others that can, is still noted.
fn read_streams(listing: &TakeListing, folder: &Path, unread: &mut Vec<Unread>) -> Measure<u64> {
    let streams = listing.streams(folder);
    let is_video =
        |holds: &StreamHolds| matches!(holds, StreamHolds::Video(_) | StreamHolds::Frames(_));
    if !streams.iter().any(|stream| is_video(&stream.holds)) {
        if listing.holds_only_sound(folder) {
            // The video may have been rendered and be gone since.
            let untold = [Unread::TakeRecord, Unread::WhoseRender];
            let untold = untold.iter().any(|why| unread.contains(why));
            return if untold {
                Measure::Unread
            } else {
                Measure::Missing
            };
        }
        unread.push(Unread::UnknownFiles);
        return Measure::Unread;
    }
    let mut shortest: Option<u64> = None;
    for stream in streams {
        let frames = match &stream.holds {
            StreamHolds::Frames(frames) => Ok(*frames),
            StreamHolds::Video(video) => avi_frames(video),
            StreamHolds::NoVideo => {
                unread.push(Unread::Stream(stream.name));
                continue;
            }
            StreamHolds::NotAStream => continue,
        };
        match frames {
            Ok(frames) => shortest = Some(shortest.map_or(frames, |least| least.min(frames))),
            Err(why) => unread.push(Unread::Video {
                stream: stream.name,
                why,
            }),
        }
    }
    shortest.map_or(Measure::Unread, Measure::Known)
}

/// The frames an AVI's header says it holds. One with no count in it, or that
/// doesn't start as an AVI does, was never finished and holds 0. One that
/// can't be read, or a video that isn't an AVI, whose frames nothing here
/// counts, is an error.
fn avi_frames(video: &Path) -> Result<u64, String> {
    use std::io::Read;
    if !has_extension(video, "avi") {
        return Err(crate::messages::take_verdict::NOT_AN_AVI.to_string());
    }
    if let Some(frames) = scanner::avi_video_frames(video).filter(|&frames| frames > 0) {
        return Ok(frames as u64);
    }
    // The count itself says nothing of a read that failed.
    std::fs::File::open(video)
        .and_then(|mut file| file.read(&mut [0; 1]))
        .map_err(|e| e.to_string())?;
    Ok(0)
}

/// The sound HLAE wrote in `folder`, if any.
fn read_sound(listing: &TakeListing, folder: &Path, unread: &mut Vec<Unread>) -> Sound {
    let Some(wav) = listing.wav_in(folder) else {
        return Sound::Off;
    };
    if take_length::is_unfinished_take(folder) {
        return Sound::Unfinished;
    }
    let secs = take_length::wav_seconds(wav);
    if secs.is_none() {
        unread.push(Unread::SoundLength);
    }
    Sound::Finished(secs)
}

/// What Studio saw of the OBS recording in `block`. No file is a whole take
/// that started on time; `None` is one that can't be told.
fn read_obs_state(block: &Path, unread: &mut Vec<Unread>) -> Option<ObsTakeState> {
    match take_state::read_checked(block) {
        Ok(state) => Some(state.unwrap_or_default()),
        Err(_) => {
            unread.push(Unread::ObsState);
            None
        }
    }
}

fn read_obs(
    take: &TakeToRead,
    found: &Found,
    state: Option<ObsTakeState>,
    probe: ProbeVideo,
    unread: &mut Vec<Unread>,
) -> ObsFiles {
    let heard = take.heard.obs;
    let known = state.unwrap_or_default();
    let started_late_ms = heard.started_late_ms.or(known.started_late_ms);
    let salvaged = heard.salvaged || known.salvaged;
    let start = if heard.not_recorded || known.not_recorded {
        ObsStart::NotRecorded
    } else if let Some(ms) = started_late_ms {
        ObsStart::Late { ms }
    } else {
        ObsStart::OnTime
    };
    // The lead-in on file is this recording's only once it ended as planned:
    // a write that failed since can leave an earlier recording's.
    let ended_as_planned = !known.recording && !salvaged && start == ObsStart::OnTime;
    let lead_ms = ended_as_planned.then_some(known.lead_ms).flatten();
    let mut files = ObsFiles {
        start,
        salvaged,
        stopped: heard.stopped || !known.recording,
        video: Measure::Unread,
        has_audio: true,
        lead_ms,
        lead_prompt: lead_ms.is_some() && known.lead_prompt,
    };
    let listing = match found {
        Found::Nothing => {
            files.video = Measure::Missing;
            return files;
        }
        Found::Unknown => return files,
        Found::Files(listing) => listing,
    };
    let streams = listing.streams(listing.newest_take());
    let video = streams.into_iter().find_map(|stream| match stream.holds {
        StreamHolds::Video(video) => Some((stream.name, video)),
        _ => None,
    });
    let Some((stream, video)) = video else {
        // OBS's own file name, when Studio couldn't rename it, among others.
        unread.push(Unread::UnknownFiles);
        return files;
    };
    // Without the state, how much of its lead-in the file should hold isn't
    // known, so its length says nothing.
    if state.is_none() {
        return files;
    }
    match probe(&video) {
        Ok(report) => {
            files.video = Measure::Known(report.secs);
            files.has_audio = report.has_audio;
        }
        Err(why) => unread.push(Unread::Video { stream, why }),
    }
    files
}

fn read_agr(found: &Found, unread: &mut Vec<Unread>) -> AgrFiles {
    let unknown = AgrFiles {
        agr: AgrFile::HasFrames,
        sound: Sound::Finished(None),
    };
    let listing = match found {
        Found::Nothing => {
            return AgrFiles {
                agr: AgrFile::Missing,
                sound: Sound::Off,
            };
        }
        Found::Unknown => return unknown,
        Found::Files(listing) => listing,
    };
    let agr = read_agr_file(listing, unread);
    let sound_folder = listing.agr_sound_folder();
    if agr == AgrFile::Missing && sound_folder.is_none() {
        unread.push(Unread::UnknownFiles);
        return unknown;
    }
    // Its length isn't judged, but a sound that can't be read may be an
    // unfinished one.
    let sound = sound_folder.map_or(Sound::Off, |folder| read_sound(listing, folder, unread));
    AgrFiles { agr, sound }
}

/// The block's `.agr`: one with frames, if any has them.
fn read_agr_file(listing: &TakeListing, unread: &mut Vec<Unread>) -> AgrFile {
    let mut found = AgrFile::Missing;
    let mut unreadable = None;
    for agr in listing.agr_files() {
        match std::fs::metadata(agr) {
            Ok(_) if agr_take::agr_has_frames(agr) => return AgrFile::HasFrames,
            Ok(_) => found = AgrFile::HeaderOnly,
            Err(e) => unreadable = Some(e.to_string()),
        }
    }
    if let Some(why) = unreadable {
        unread.push(Unread::Agr(why));
        return AgrFile::HasFrames;
    }
    found
}

#[cfg(test)]
#[path = "take_evidence_tests.rs"]
mod tests;
