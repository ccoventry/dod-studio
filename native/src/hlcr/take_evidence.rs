//! What a take on disk holds, read once, for the one rule on when a take
//! counts as Captured (`take_verdict`, #1674).
//!
//! [`gather`] reads the take's files and puts them together with what its
//! batch heard ([`Heard`]) into the rule's [`TakeEvidence`];
//! [`Gathered::answer`] is the rule's word on it. It only reads: it never
//! writes, moves or deletes anything, and it waits for nothing, so the caller
//! calls it once the take's files are closed (an AVI reads as 0 frames until
//! HLAE's FFmpeg closes it).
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
//! when it was rendered stands: [`Gathered::RenderedAndDeleted`].
//!
//! Where the files are, by mode, under the block folder:
//! - **Frame sequence, direct-to-video:** `take0000/<stream>/` with frames or
//!   an AVI, and `take0000/sound.wav`. HLAE writes each stream with an FFmpeg
//!   of its own, so the shortest stream is the take's length: a HUD stream
//!   that stopped alone is a part of the take that is missing. When HLAE
//!   numbered more than one `take*` folder, the newest that holds anything is
//!   the take: it is the one the hook's last summary is about.
//! - **OBS:** `take0000/all/video.<ext>`, its sound inside, and what Studio
//!   saw of the recording in the block folder (`obs::take_state`).
//! - **AGR:** the `.agr` in the block folder, and its sound beside it, or
//!   still in `take0000` when nobody has moved it yet
//!   (`agr_take::place_take_sound`).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::agr_take;
use super::combine;
use super::scanner;
use super::take_frames;
use super::take_length;
use super::take_meta::{self, RenderOutcome};
use super::take_plan::{self, TakePlan};
use super::take_settings::CaptureSettings;
use super::take_verdict::{
    self, AgrFile, AgrFiles, CutShortBy, Measure, MovieFiles, ObsFiles, ObsStart, Reach, Sound,
    TakeEvidence, TakeFiles, TakeVerdict,
};
use crate::capture_engine::ClipSummary;
use crate::obs::take_state::{self, ObsTakeState};
use crate::patch::CaptureMode;
use crate::sys::file_presence::FilePresence;

/// How many folders deep a take's own files sit: `take0000/<stream>/`, and
/// one more for the preview pictures (`take_frames::PREVIEW_DIR`).
const TAKE_DEPTH: usize = 4;

/// Longest one FFmpeg look at an OBS video may run: it only reads the file's
/// header.
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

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

/// What the OBS session told the batch about a clip. The session writes the
/// same into the take's state file, but the fault that failed OBS can fail
/// that write too, so either one saying it is enough.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObsHeard {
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
    /// `dodstudio_obs_take.json` is there and can't be read, so whether OBS
    /// started late or was stopped isn't known.
    ObsState,
    /// The video is there and its length can't be read.
    VideoLength(String),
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
    /// to read, and the verdict it had then stands.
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
/// the disk (a folder listing per stream, file headers), so never on the
/// window's thread.
pub fn gather(take: &TakeToRead, probe: ProbeVideo) -> Gathered {
    let folder = look_at(take.block_folder, |path| {
        FilePresence::new().drive_answers(path)
    });
    gather_in(take, folder, probe)
}

/// An OBS video's length and whether it has sound, from `ffmpeg -i`'s report
/// on it.
pub async fn probe_obs_video(
    ffmpeg: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<VideoReport, String> {
    let name = video.to_string_lossy();
    let args = ["-hide_banner", "-i", name.as_ref()].map(String::from);
    // `ffmpeg -i` with no output exits 1 after printing the report.
    let run = take_frames::run_ffmpeg(ffmpeg, &args, cancel, PROBE_TIMEOUT).await?;
    let report = combine::parse_report(&name, &run.stderr)
        .filter(|report| report.duration_secs > 0.0)
        .ok_or(crate::messages::take_verdict::NO_VIDEO_LENGTH)?;
    Ok(VideoReport {
        secs: report.duration_secs,
        has_audio: report.audio_codec.is_some(),
    })
}

/// What a take's block folder is, before looking for the take in it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BlockFolder {
    /// Not there, or nothing in it but Studio's own files.
    Empty,
    HoldsFiles,
    DriveGone,
    Unreadable(String),
}

fn look_at(block: &Path, drive_answers: impl FnOnce(&Path) -> bool) -> BlockFolder {
    let is_there = match std::fs::read_dir(block) {
        Ok(_) => true,
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) if drive_answers(block) => return BlockFolder::Unreadable(e.to_string()),
        Err(_) => return BlockFolder::DriveGone,
    };
    if !is_there {
        return if drive_answers(block) {
            BlockFolder::Empty
        } else {
            BlockFolder::DriveGone
        };
    }
    match holds_files(block, TAKE_DEPTH) {
        Ok(true) => BlockFolder::HoldsFiles,
        Ok(false) => BlockFolder::Empty,
        Err(e) => BlockFolder::Unreadable(e.to_string()),
    }
}

/// Whether `folder` holds a file that isn't Studio's own record of the take,
/// `depth` folders down. Lists every folder even once it found one, so a
/// folder that can't be listed is an error rather than a stream nobody
/// missed.
fn holds_files(folder: &Path, depth: usize) -> std::io::Result<bool> {
    let mut found = false;
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_file() {
            found |= !take_meta::is_metadata(&entry.file_name());
        } else if kind.is_dir() && depth > 1 {
            found |= holds_files(&entry.path(), depth - 1)?;
        }
    }
    Ok(found)
}

fn gather_in(take: &TakeToRead, folder: BlockFolder, probe: ProbeVideo) -> Gathered {
    if folder != BlockFolder::HoldsFiles && was_rendered(take.block_folder) {
        return Gathered::RenderedAndDeleted;
    }
    let mut unread = Vec::new();
    let holds_files = match folder {
        BlockFolder::Empty => Some(false),
        BlockFolder::HoldsFiles => Some(true),
        BlockFolder::DriveGone => {
            unread.push(Unread::DriveGone);
            None
        }
        BlockFolder::Unreadable(why) => {
            unread.push(Unread::Folder(why));
            None
        }
    };
    let (files, cut_by_batch_end) = match take.mode {
        CaptureMode::FrameSequence | CaptureMode::DirectToVideo => {
            let movie = read_movie(take, holds_files, &mut unread);
            let files = if take.mode == CaptureMode::FrameSequence {
                TakeFiles::FrameSequence(movie)
            } else {
                TakeFiles::DirectToVideo(movie)
            };
            (files, false)
        }
        CaptureMode::Obs => {
            let state = read_obs_state(take.block_folder, holds_files, &mut unread);
            let files = read_obs(take, holds_files, state, probe, &mut unread);
            let cut = state.is_some_and(|state| state.cut_by_batch_end);
            (TakeFiles::Obs(files), cut)
        }
        CaptureMode::Agr => {
            let files = read_agr(take.block_folder, holds_files, &mut unread);
            (TakeFiles::Agr(files), false)
        }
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

/// Whether the take's render history shows a finished render: with nothing
/// left of the take itself, it was rendered and then deleted (#861).
fn was_rendered(block: &Path) -> bool {
    take_meta::read_history(block)
        .iter()
        .any(|render| render.outcome == RenderOutcome::Finished)
}

/// HLAE's numbered `take*` folders in `block`, newest first, then the block
/// itself.
fn newest_first(block: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = take_length::take_folders(block)
        .into_iter()
        .filter(|folder| folder != block)
        .collect();
    folders.sort_by_key(|folder| {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        // `take10000` comes after `take9999`.
        std::cmp::Reverse((name.len(), name.to_lowercase()))
    });
    folders.push(block.to_path_buf());
    folders
}

/// `holds_files` is `None` when the folder couldn't be looked at, which
/// `unread` already says.
fn read_movie(
    take: &TakeToRead,
    holds_files: Option<bool>,
    unread: &mut Vec<Unread>,
) -> MovieFiles {
    let capture_fps = u32::try_from(take.capture_fps).unwrap_or(0);
    let files = |video, sound| MovieFiles {
        video,
        sound,
        capture_fps,
    };
    match holds_files {
        None => return files(Measure::Unread, Sound::Finished(None)),
        Some(false) => return files(Measure::Missing, Sound::Off),
        Some(true) => {}
    }
    let found = newest_first(take.block_folder)
        .into_iter()
        .map(|folder| (scanner::collect_image_folders(&folder), folder))
        .find(|(streams, folder)| !streams.is_empty() || scanner::take_wav(folder).is_some());
    let Some((streams, folder)) = found else {
        unread.push(Unread::UnknownFiles);
        return files(Measure::Unread, Sound::Finished(None));
    };
    let video = if !streams.is_empty() {
        shortest_stream(&streams, unread)
    } else if scanner::holds_no_picture(take.block_folder) {
        Measure::Missing
    } else {
        // A picture somewhere the scan doesn't look: not a take with none.
        unread.push(Unread::UnknownFiles);
        Measure::Unread
    };
    let counted_by_game = take.heard.game.as_ref().is_some_and(|g| g.frames.is_some());
    if capture_fps == 0 && !counted_by_game {
        unread.push(Unread::CaptureRate);
    }
    files(video, read_sound(&folder, unread))
}

/// The frames of the shortest of `streams`: each has an FFmpeg of its own,
/// and one that stopped alone leaves the take short of it. Unread when none
/// can be counted; one that can't be, beside others that can, is still noted.
fn shortest_stream(streams: &[PathBuf], unread: &mut Vec<Unread>) -> Measure<u64> {
    let mut shortest = None;
    for stream in streams {
        match stream_frames(stream) {
            Ok(frames) => {
                shortest = Some(shortest.map_or(frames, |least: u64| least.min(frames)));
            }
            Err(why) => unread.push(Unread::VideoLength(why)),
        }
    }
    shortest.map_or(Measure::Unread, Measure::Known)
}

/// The frames `stream` holds: a sequence's files, or what its AVI's header
/// says. An AVI with no frame count in it, or no header at all, was never
/// finished and holds 0; one that can't be opened, or a video that isn't an
/// AVI, whose frames nothing here counts, is an error.
fn stream_frames(stream: &Path) -> Result<u64, String> {
    let readable = match scanner::stream_video_path(stream) {
        Some(video) if !has_extension(&video, "avi") => {
            return Err(crate::messages::take_verdict::NOT_AN_AVI.to_string());
        }
        Some(video) => std::fs::File::open(video).map(drop),
        None => std::fs::read_dir(stream).map(drop),
    };
    readable.map_err(|e| e.to_string())?;
    Ok(scanner::stream_frame_count(stream) as u64)
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
}

/// The sound in `folder`: the wav HLAE wrote there, if any.
fn read_sound(folder: &Path, unread: &mut Vec<Unread>) -> Sound {
    let Some(wav) = scanner::take_wav(folder) else {
        return Sound::Off;
    };
    if take_length::is_unfinished_take(folder) {
        return Sound::Unfinished;
    }
    let secs = take_length::wav_seconds(&wav);
    if secs.is_none() {
        unread.push(Unread::SoundLength);
    }
    Sound::Finished(secs)
}

/// What Studio saw of the OBS recording in `block`. No file is a whole take
/// that started on time; `None` is one that can't be told.
fn read_obs_state(
    block: &Path,
    holds_files: Option<bool>,
    unread: &mut Vec<Unread>,
) -> Option<ObsTakeState> {
    // The folder that couldn't be read is said once.
    holds_files?;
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
    holds_files: Option<bool>,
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
    let lead = ended_as_planned.then_some(known.lead_ms).flatten();
    let mut files = ObsFiles {
        start,
        salvaged,
        stopped: !known.recording,
        video: Measure::Unread,
        has_audio: true,
        lead_ms: lead,
        lead_prompt: lead.is_some() && known.lead_prompt,
    };
    match holds_files {
        None => return files,
        Some(false) => {
            files.video = Measure::Missing;
            return files;
        }
        Some(true) => {}
    }
    let video = newest_first(take.block_folder)
        .iter()
        .flat_map(|folder| scanner::collect_image_folders(folder))
        .find_map(|stream| scanner::stream_video_path(&stream));
    let Some(video) = video else {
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
        Err(why) => unread.push(Unread::VideoLength(why)),
    }
    files
}

fn read_agr(block: &Path, holds_files: Option<bool>, unread: &mut Vec<Unread>) -> AgrFiles {
    match holds_files {
        // There may well be one: `unread` says it couldn't be looked at.
        None => {
            return AgrFiles {
                agr: AgrFile::HasFrames,
                sound: Sound::Finished(None),
            };
        }
        Some(false) => {
            return AgrFiles {
                agr: AgrFile::Missing,
                sound: Sound::Off,
            };
        }
        Some(true) => {}
    }
    let sound_folder = if scanner::take_wav(block).is_some() {
        Some(block.to_path_buf())
    } else {
        agr_take::take_sound(block).and_then(|wav| wav.parent().map(Path::to_path_buf))
    };
    AgrFiles {
        agr: read_agr_file(block, unread),
        sound: sound_folder.map_or(Sound::Off, |folder| read_agr_sound(&folder)),
    }
}

/// An AGR take's sound. Its length isn't judged, so one that can't be read is
/// nothing to say.
fn read_agr_sound(folder: &Path) -> Sound {
    read_sound(folder, &mut Vec::new())
}

/// The block's `.agr`: one with frames, if any has them.
fn read_agr_file(block: &Path, unread: &mut Vec<Unread>) -> AgrFile {
    let mut found = AgrFile::Missing;
    let mut why = None;
    for entry in std::fs::read_dir(block).into_iter().flatten().flatten() {
        let path = entry.path();
        if !has_extension(&path, "agr") {
            continue;
        }
        match std::fs::metadata(&path) {
            Ok(_) if agr_take::agr_has_frames(&path) => return AgrFile::HasFrames,
            Ok(_) => found = AgrFile::HeaderOnly,
            Err(e) => why = Some(e.to_string()),
        }
    }
    match why {
        Some(why) => {
            unread.push(Unread::Agr(why));
            AgrFile::HasFrames
        }
        None => found,
    }
}

#[cfg(test)]
#[path = "take_evidence_tests.rs"]
mod tests;
