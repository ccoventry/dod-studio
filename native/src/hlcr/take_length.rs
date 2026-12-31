//! Whether a take's video runs as long as its audio (#1105).
//!
//! HLAE's FFmpeg can stop writing mid-clip (out of memory, a disk error, a
//! crash) while the game plays the clip to its end. The take folder is then
//! full of files and Render Studio admits it, so "captured" and "renderable"
//! both pass; only its length gives it away. HLAE writes the clip's audio
//! itself, to `sound.wav` beside the video, so the audio runs the whole clip
//! even when the video stops: a video well short of its audio, whichever of
//! the take's streams it is, is a partial take. Not captured, so never
//! rendered or deleted automatically, the same as a clip Cancel cut short
//! (#1081).
//!
//! The audio is the yardstick because it measures what HLAE actually ran.
//! The batch's planned record span is the fallback: since #1084 it is on
//! the `viewdemo` clock, and plans match their takes to within a frame
//! (`capture_engine::clip_verdict`, #1398: 16.75 s of 16.76 s). A take with no sound at
//! all (the game's sound export was off, #2300) has no audio to measure, so
//! its video is held to the plan instead, with the same slack `take_plan`'s
//! length check allows; a take with neither is not judged.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::take_plan::TakePlan;
use crate::obs::take_state;

/// How much shorter than its audio a take's video may be and still count as
/// whole: a tenth, and never less than half a second, so a frame or two at
/// either end of a short clip never trips it. A video that stopped early is
/// short by far more (the #885 live test: 1.83 s of 10 s).
pub const SHORT_SHARE: f64 = 0.1;
pub const SHORT_MIN_SECONDS: f64 = 0.5;

/// Why a take's own files show it partial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartialCause {
    /// Its video stops well before its audio (#1105), or, for a take with
    /// no sound, before the batch's plan (#2300).
    StoppedEarly,
    /// It holds no video frames at all, whatever its audio says (#2014).
    NoFrames,
    /// HLAE never finished its sound file: the recording was cut off
    /// mid-clip (the drive under it went, or the game or HLAE ended),
    /// however many frames its video reads (#2014).
    CutOff,
    /// Its capture drive was seen gone while it was written, and its files
    /// can't show it whole (#2014): what is left for a take whose files
    /// prove nothing either way (OBS, a take recorded without sound), and
    /// for an AGR take, whose frames can't be counted.
    DriveWent,
}

/// A take its own files show partial: why, and its lengths as far as they
/// read.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct PartialTake {
    pub cause: PartialCause,
    /// `None` when its frames can't be counted (OBS, AGR: no video frames)
    /// or the capture rate is unknown.
    pub video_secs: Option<f64>,
    /// How long the video should run: its audio's length, or the plan's for
    /// a take with no sound (#2300), as `against` says. `None` when it has
    /// a wav whose length can't be read, or no wav and no plan. Sent as
    /// `audio_secs`, the name the Capture tab's Last Batch reads.
    pub audio_secs: Option<f64>,
    /// Which of the two `audio_secs` is.
    pub against: MeasuredAgainst,
}

/// What a take's video length is measured against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasuredAgainst {
    /// The take's own `sound.wav`.
    Sound,
    /// The batch's plan for the block: the take has no sound (#2300).
    Plan,
}

/// Whether `video` seconds against `audio` seconds is short. An unknown or
/// empty audio length never is.
pub fn is_short(video: f64, audio: f64) -> bool {
    if !(audio.is_finite() && audio > 0.0 && video.is_finite()) {
        return false;
    }
    audio - video > (audio * SHORT_SHARE).max(SHORT_MIN_SECONDS)
}

/// The take folders under a block folder: the block itself and HLAE's
/// numbered `take*` folders inside it.
pub(crate) fn take_folders(block_folder: &Path) -> Vec<PathBuf> {
    let mut folders = vec![block_folder.to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(block_folder) {
        folders.extend(
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .starts_with("take")
                })
                .map(|e| e.path()),
        );
    }
    folders
}

/// How a take's sound file says its recording ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WavEnd {
    /// No sound file (OBS, sound not recorded) or one that can't be opened:
    /// no evidence either way.
    Missing,
    /// HLAE filled in its `data` size at the stop, and the file holds it.
    Finished,
    /// A header with no sound after it and no size: no evidence either way,
    /// since a recording with no sound reads the same.
    Silent,
    /// Cut off: its `data` size was never filled in while sound follows the
    /// header, or the file ends inside its header.
    Unfinished,
}

/// One take folder's files, read once.
struct TakeFiles {
    /// Of its shortest stream.
    frames: Option<usize>,
    /// Every stream whose frames were counted has none.
    no_frames: bool,
    /// Whether it has a sound file at all, read or not (#2300).
    has_wav: bool,
    audio_secs: Option<f64>,
    wav: WavEnd,
}

impl TakeFiles {
    fn read(folder: &Path) -> Self {
        // The shortest stream: HLAE writes each with an FFmpeg of its own, and
        // a HUD stream that stopped alone ends the HUD's video early.
        let counts = super::scanner::stream_frame_counts(folder);
        let frames = counts.iter().copied().min();
        let no_frames = !counts.is_empty() && counts.iter().all(|&n| n == 0);
        let wav = super::scanner::take_wav(folder);
        let has_wav = wav.is_some();
        let header = wav.and_then(|wav| read_wav_header(&wav));
        let Some((buf, file_len)) = header else {
            return Self {
                frames,
                no_frames,
                has_wav,
                audio_secs: None,
                wav: WavEnd::Missing,
            };
        };
        Self {
            frames,
            no_frames,
            has_wav,
            audio_secs: wav_seconds_in(&buf, file_len),
            wav: wav_end_in(&buf, file_len),
        }
    }

    /// Its shortest stream's length at `capture_fps`; `None` when its frames weren't
    /// counted or the rate is unknown.
    fn video_secs(&self, capture_fps: i32) -> Option<f64> {
        let frames = self.frames?;
        (capture_fps > 0).then(|| frames as f64 / f64::from(capture_fps))
    }

    /// How long its video should run, in seconds: its wav's length, or the
    /// plan's video length when it has no wav (#2300). A wav whose header
    /// can't be read is not passed over for the plan: that take has sound,
    /// unread.
    fn expected_length(&self, plan: Option<&TakePlan>) -> Option<(f64, MeasuredAgainst)> {
        if self.has_wav {
            self.audio_secs.map(|secs| (secs, MeasuredAgainst::Sound))
        } else {
            plan.map(|plan| (plan.video_length_secs(), MeasuredAgainst::Plan))
        }
    }

    /// Its files prove it whole: frames, a finished wav that holds sound, and
    /// a video not short of that sound.
    fn shows_whole(&self, capture_fps: i32) -> bool {
        let (Some(video), Some(audio)) = (self.video_secs(capture_fps), self.audio_secs) else {
            return false;
        };
        self.frames.is_some_and(|n| n > 0)
            && audio > 0.0
            && self.wav == WavEnd::Finished
            && !is_short(video, audio)
    }
}

fn read_takes(block_folder: &Path) -> Vec<TakeFiles> {
    take_folders(block_folder)
        .iter()
        .map(|folder| TakeFiles::read(folder))
        .collect()
}

/// `cause` with the longest video and audio any of `takes` reads, a take's
/// video being as long as its shortest stream.
fn partial_of(cause: PartialCause, takes: &[TakeFiles], capture_fps: i32) -> PartialTake {
    let longest =
        |secs: &dyn Fn(&TakeFiles) -> Option<f64>| takes.iter().filter_map(secs).reduce(f64::max);
    PartialTake {
        cause,
        video_secs: longest(&|t| t.video_secs(capture_fps)),
        audio_secs: longest(&|t| t.audio_secs),
        against: MeasuredAgainst::Sound,
    }
}

/// The take under `block_folder` judged by its own files, read once
/// (#1105, #2014): [`cut_off_take`]'s cause first, then [`short_take`]'s,
/// then, when its capture drive was seen gone while it was written
/// (`drive_went`), [`unconfirmed_take`]'s. `None` when none applies. The
/// settle verdict and the take check both judge a take by this. `plan` is
/// the batch's plan for the block, which a take with no sound is held to
/// (#2300).
///
/// A sound file HLAE never finished comes first because it says why the
/// take is partial: the recording was cut off, and its video was cut with
/// it, often before HLAE's FFmpeg wrote the AVI's frame count, which then
/// reads 0 (the owner's step 47 on #2020: a stick pulled during the last
/// clip left a wav whose `data` size is 0 beside a 56.9 MB AVI reading no
/// frames). "No frames" and "stopped early" are for a take whose sound file
/// HLAE did finish.
pub fn partial_take(
    block_folder: &Path,
    capture_fps: i32,
    plan: Option<&TakePlan>,
    drive_went: bool,
) -> Option<PartialTake> {
    let takes = read_takes(block_folder);
    cut_off_in(&takes, capture_fps)
        .or_else(|| short_in(&takes, capture_fps, plan))
        .or_else(|| {
            drive_went
                .then(|| unconfirmed_in(&takes, capture_fps))
                .flatten()
        })
}

/// The take under `block_folder` (or the take folder itself) checked
/// against its own audio, or against `plan` (the batch's plan for the
/// block) when it has no wav (#2300), its video counted at `capture_fps`
/// frames a second and as long as its shortest stream. A take none of whose
/// counted streams holds a frame is partial whatever its audio says ([`PartialCause::NoFrames`]): a drive
/// pulled a second into the clip left an AVI never finalised beside a wav
/// with no sound in it yet, and both lengths read 0 (#2014, the owner's
/// step 20b). `None` when it's whole or its video length is unknown: an OBS
/// take (audio inside a video whose frames aren't counted), an AGR take (no
/// video frames to count), or no capture rate; or when frames were counted
/// but how long it should run is unknown (a wav whose length can't be read,
/// or no wav and no plan).
pub fn short_take(
    block_folder: &Path,
    capture_fps: i32,
    plan: Option<&TakePlan>,
) -> Option<PartialTake> {
    short_in(&read_takes(block_folder), capture_fps, plan)
}

fn short_in(takes: &[TakeFiles], capture_fps: i32, plan: Option<&TakePlan>) -> Option<PartialTake> {
    takes.iter().find_map(|take| {
        let video_secs = take.video_secs(capture_fps)?;
        let expected = take.expected_length(plan);
        let (cause, audio_secs, against) = if take.no_frames {
            let (audio_secs, against) = expected.map_or(
                (take.audio_secs, MeasuredAgainst::Sound),
                |(secs, against)| (Some(secs), against),
            );
            (PartialCause::NoFrames, audio_secs, against)
        } else {
            let (expected_secs, against) = expected?;
            if !is_short(video_secs, expected_secs) {
                return None;
            }
            (PartialCause::StoppedEarly, Some(expected_secs), against)
        };
        Some(PartialTake {
            cause,
            video_secs: Some(video_secs),
            audio_secs,
            against,
        })
    })
}

/// The takes of `short` that `judge` still calls short once their files stop
/// growing, looked at every `every` and for no longer than about `limit`. An
/// AVI reads as 0 frames until its FFmpeg closes it, and after the game is
/// gone a slow codec's goes on encoding the frames it was handed, seconds
/// after the small HUD streams are done.
pub fn still_short(
    mut short: Vec<(usize, PartialTake)>,
    judge: impl Fn(usize) -> Option<PartialTake>,
    bytes: impl Fn(usize) -> u64,
    every: Duration,
    limit: Duration,
) -> Vec<(usize, PartialTake)> {
    let started = Instant::now();
    let mut growing = true;
    while growing && !short.is_empty() {
        let before: Vec<u64> = short.iter().map(|&(take, _)| bytes(take)).collect();
        std::thread::sleep(every);
        let now = short.iter().map(|&(take, _)| bytes(take));
        growing = !now.eq(before) && started.elapsed() < limit;
        short = short
            .into_iter()
            .filter_map(|(take, _)| judge(take).map(|s| (take, s)))
            .collect();
    }
    short
}

/// The take under `block_folder` as [`PartialCause::CutOff`] when HLAE
/// never finished its `sound.wav` (#2014): its `data` size, which HLAE
/// writes when the recording stops, is still unset with sound after the
/// header, or the file ends inside its header. A drive that goes while the
/// take is written takes HLAE's open file with it, so the stop's write never
/// lands, even when the drive is back before the clip ends; the video's own
/// header can't tell (an AVI cut past its first gigabyte reads the frame
/// count written at that mark). An AGR take is judged the same way: HLAE
/// records its sound into the take folder like any other, and the batch's
/// end moves it beside the `.agr`, in the block folder, where it is still
/// read. `None` for a finished wav, one with no sound, or none at all (OBS,
/// a take recorded without sound): those prove nothing.
pub fn cut_off_take(block_folder: &Path, capture_fps: i32) -> Option<PartialTake> {
    cut_off_in(&read_takes(block_folder), capture_fps)
}

fn cut_off_in(takes: &[TakeFiles], capture_fps: i32) -> Option<PartialTake> {
    takes
        .iter()
        .any(|take| take.wav == WavEnd::Unfinished)
        .then(|| partial_of(PartialCause::CutOff, takes, capture_fps))
}

/// A take whose capture drive went away while it was written (#2014),
/// unless its own files show it whole: frames counted and more than none, a
/// wav whose `data` size HLAE filled in at the clip's stop and that holds
/// sound, and a video not short of that sound. A take that settled once
/// the drive was back is otherwise taken for whole by its size alone (the
/// owner's step 20b: a 1-frame render, the take deleted). Its lengths as far
/// as they read when it can't be shown whole; `None` when it can. An OBS
/// or AGR take (no frames counted), or one with no capture rate, can never
/// be shown whole this way.
pub fn unconfirmed_take(block_folder: &Path, capture_fps: i32) -> Option<PartialTake> {
    unconfirmed_in(&read_takes(block_folder), capture_fps)
}

fn unconfirmed_in(takes: &[TakeFiles], capture_fps: i32) -> Option<PartialTake> {
    (!takes.iter().any(|take| take.shows_whole(capture_fps)))
        .then(|| partial_of(PartialCause::DriveWent, takes, capture_fps))
}

/// How much of the file to read looking for the `fmt ` and `data` chunks:
/// HLAE writes them first.
const WAV_HEADER_SCAN_BYTES: usize = 4096;

/// A wav's length in seconds from its header: the `data` chunk's size over
/// the `fmt ` chunk's byte rate. A `data` size the header never filled in
/// (0, or past the end of the file: the writer was killed) gives way to the
/// bytes the file holds after it. `None` for anything that isn't a PCM wav
/// header.
pub fn wav_seconds(path: &Path) -> Option<f64> {
    let (buf, file_len) = read_wav_header(path)?;
    wav_seconds_in(&buf, file_len)
}

/// A wav's length in seconds as its header has it, sound the file lost since
/// (a drive that failed) included. As [`wav_seconds`] where the header never
/// got a size.
pub fn wav_promised_seconds(path: &Path) -> Option<f64> {
    let (buf, file_len) = read_wav_header(path)?;
    let chunk = data_chunk_in(&buf)?;
    if chunk.size == 0 {
        return wav_seconds_in(&buf, file_len);
    }
    Some(f64::from(chunk.size) / f64::from(chunk.byte_rate?))
}

/// Whether the take under `block_folder` (or the take folder itself) was
/// never finished: HLAE fills in its `sound.wav`'s `data` size when the
/// recording stops, so a size still unset with sound after the header (or a
/// file that ends inside its header) means the game or HLAE ended mid-clip.
/// Its video stops at the same moment, so [`short_take`] can't tell; this
/// is how a batch nobody watched end tells a partial take from a whole one
/// without the batch's markers (#20, live: a game killed 10 s into a 27 s
/// clip left `data` = 0 over 0.9 MB of sound). `false` without a wav (OBS,
/// no sound). The same test as [`cut_off_take`], without the lengths.
pub fn is_unfinished_take(block_folder: &Path) -> bool {
    take_folders(block_folder).into_iter().any(|folder| {
        super::scanner::take_wav(&folder)
            .and_then(|wav| read_wav_header(&wav))
            .is_some_and(|(buf, file_len)| wav_end_in(&buf, file_len) == WavEnd::Unfinished)
    })
}

/// Why the take at `take_folder` is not the whole clip, whichever mode
/// captured it: what OBS mode recorded beside it (#2110), or a sound file
/// never finished. `None` for a whole take. Reads that file and the sound
/// file's header.
pub fn why_partial(take_folder: &Path) -> Option<take_state::PartialTake> {
    take_state::partial_take(take_folder).or_else(|| {
        is_unfinished_take(take_folder).then_some(take_state::PartialTake::SoundUnfinished)
    })
}

/// The start of the wav at `path` and the file's length.
fn read_wav_header(path: &Path) -> Option<(Vec<u8>, u64)> {
    let file_len = std::fs::metadata(path).ok()?.len();
    let mut buf = vec![0u8; WAV_HEADER_SCAN_BYTES];
    let read = std::fs::File::open(path).ok()?.read(&mut buf).ok()?;
    buf.truncate(read);
    Some((buf, file_len))
}

/// A wav's `data` chunk as its header gives it.
struct DataChunk {
    /// Where the chunk's bytes start.
    body: usize,
    /// The size the header says; 0 until the writer fills it in.
    size: u32,
    /// The `fmt ` chunk's byte rate, when one came before.
    byte_rate: Option<u32>,
}

impl DataChunk {
    /// The writer never filled the size in: 0, or past the end of a file
    /// holding `after` bytes after the header (it was killed).
    fn size_unset(&self, after: u64) -> bool {
        self.size == 0 || u64::from(self.size) > after
    }
}

fn data_chunk_in(buf: &[u8]) -> Option<DataChunk> {
    if buf.len() < 12 || &buf[0..4] != b"RIFF" || &buf[8..12] != b"WAVE" {
        return None;
    }
    let u32_at = |at: usize| {
        buf.get(at..at + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let mut pos = 12usize;
    let mut byte_rate = None;
    while pos + 8 <= buf.len() {
        let id = &buf[pos..pos + 4];
        let size = u32_at(pos + 4)?;
        let body = pos + 8;
        match id {
            b"fmt " => byte_rate = u32_at(body + 8).filter(|&r| r > 0),
            b"data" => {
                return Some(DataChunk {
                    body,
                    size,
                    byte_rate,
                });
            }
            _ => {}
        }
        pos = body
            .checked_add(size as usize)?
            .checked_add(size as usize & 1)?;
    }
    None
}

fn wav_seconds_in(buf: &[u8], file_len: u64) -> Option<f64> {
    let chunk = data_chunk_in(buf)?;
    let rate = f64::from(chunk.byte_rate?);
    let after = file_len.saturating_sub(chunk.body as u64);
    let bytes = if chunk.size_unset(after) {
        after
    } else {
        u64::from(chunk.size)
    };
    Some(bytes as f64 / rate)
}

/// How the wav whose first bytes are `buf` (of `file_len`) ended. HLAE
/// writes the whole header, `data` chunk included, as the clip starts, so a
/// file that ends before it was cut inside it; a longer file without one
/// isn't HLAE's and proves nothing.
fn wav_end_in(buf: &[u8], file_len: u64) -> WavEnd {
    let Some(chunk) = data_chunk_in(buf) else {
        return if file_len <= buf.len() as u64 {
            WavEnd::Unfinished
        } else {
            WavEnd::Missing
        };
    };
    let after = file_len.saturating_sub(chunk.body as u64);
    match (chunk.size_unset(after), after > 0) {
        (false, _) => WavEnd::Finished,
        (true, true) => WavEnd::Unfinished,
        (true, false) => WavEnd::Silent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// A PCM wav header for `secs` at 22050 Hz, 16-bit stereo (HLAE's
    /// format), with `data_size` written as given.
    fn wav_header(data_size: u32) -> Vec<u8> {
        let mut w = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes()); // PCM
        w.extend_from_slice(&2u16.to_le_bytes()); // stereo
        w.extend_from_slice(&22050u32.to_le_bytes());
        w.extend_from_slice(&(22050u32 * 4).to_le_bytes()); // byte rate
        w.extend_from_slice(&4u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_size.to_le_bytes());
        w
    }

    fn wav(secs: f64) -> Vec<u8> {
        let bytes = (secs * 22050.0 * 4.0) as u32;
        let mut w = wav_header(bytes);
        w.resize(w.len() + bytes as usize, 0);
        w
    }

    #[test]
    fn a_video_that_stopped_early_is_short() {
        // The #885 live test: 1.83 s of a 10 s clip.
        assert!(is_short(1.83, 10.0));
        assert!(is_short(0.0, 3.0));
    }

    #[test]
    fn a_whole_take_is_not_short() {
        assert!(!is_short(19.33, 19.33));
        assert!(!is_short(10.2, 10.0));
        assert!(!is_short(9.2, 10.0));
        // On a short clip the half-second floor is the margin.
        assert!(!is_short(1.6, 2.0));
        assert!(is_short(1.4, 2.0));
        // On a long one, a tenth.
        assert!(!is_short(55.0, 60.0));
        assert!(is_short(53.0, 60.0));
    }

    #[test]
    fn an_unknown_audio_length_is_never_short() {
        assert!(!is_short(1.0, 0.0));
        assert!(!is_short(1.0, -5.0));
        assert!(!is_short(1.0, f64::NAN));
        assert!(!is_short(f64::NAN, 10.0));
    }

    #[test]
    fn a_wav_is_timed_by_its_header_or_by_what_follows_it() {
        let w = wav(2.5);
        assert_eq!(wav_seconds_in(&w, w.len() as u64), Some(2.5));
        // A data size never filled in: the bytes after the header.
        let mut w = wav_header(0);
        let header = w.len();
        w.resize(header + 22050 * 4, 0);
        assert_eq!(wav_seconds_in(&w, w.len() as u64), Some(1.0));
        // Not a wav.
        assert_eq!(wav_seconds_in(b"RIFF\0\0\0\0AVI ", 12), None);
        assert_eq!(wav_seconds_in(b"", 0), None);
    }

    #[test]
    fn a_wav_whose_size_was_never_filled_in_is_unfinished() {
        let mut w = wav_header(0);
        let header = w.len();
        w.resize(header + 22050 * 4, 0);
        assert_eq!(wav_end_in(&w, w.len() as u64), WavEnd::Unfinished);
        // A size past the end of the file: cut off after it was written.
        let mut w = wav_header(22050 * 4 * 10);
        w.resize(header + 22050 * 4, 0);
        assert_eq!(wav_end_in(&w, w.len() as u64), WavEnd::Unfinished);
    }

    /// #2014: a FAT32 stick pulled mid-clip can leave the wav shorter than
    /// the header HLAE wrote at the clip's start, or empty.
    #[test]
    fn a_wav_that_ends_inside_its_header_is_unfinished() {
        let w = wav_header(0);
        assert_eq!(wav_end_in(&w[..20], 20), WavEnd::Unfinished);
        assert_eq!(wav_end_in(b"", 0), WavEnd::Unfinished);
        assert_eq!(wav_end_in(b"RIFF\0\0\0\0AVI ", 12), WavEnd::Unfinished);
    }

    #[test]
    fn a_cut_off_wav_still_says_how_long_it_was() {
        let folder = Scratch::new("take_length_promised");
        let path = folder.join("sound.wav");
        let whole = wav(2.5);
        std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        assert_eq!(wav_promised_seconds(&path), Some(2.5));
        assert!(wav_seconds(&path).unwrap() < 1.3);
        // Never given a size: the sound that is there.
        let mut unset = wav_header(0);
        unset.resize(unset.len() + 22050 * 4, 0);
        std::fs::write(&path, unset).unwrap();
        assert_eq!(wav_promised_seconds(&path), Some(1.0));
    }

    #[test]
    fn a_finished_wav_is_finished() {
        let w = wav(2.5);
        assert_eq!(wav_end_in(&w, w.len() as u64), WavEnd::Finished);
    }

    /// No sound was ever written: a recording with no sound reads the same,
    /// so it proves nothing.
    #[test]
    fn a_wav_with_nothing_after_its_header_is_silent() {
        let w = wav_header(0);
        assert_eq!(wav_end_in(&w, w.len() as u64), WavEnd::Silent);
    }

    /// A file past the scanned bytes with no `data` chunk in them isn't a
    /// wav HLAE wrote: no evidence.
    #[test]
    fn a_long_file_with_no_data_chunk_proves_nothing() {
        let mut w = b"RIFF\0\0\0\0WAVE".to_vec();
        w.resize(WAV_HEADER_SCAN_BYTES, 0);
        assert_eq!(
            wav_end_in(&w, 10 * WAV_HEADER_SCAN_BYTES as u64),
            WavEnd::Missing
        );
    }

    #[test]
    fn a_take_is_unfinished_by_its_wav_inside_hlaes_take_folder() {
        let block = Scratch::new("take_length_unfinished");
        let take = block.path().join("take0000");
        bmp_take(&take, 30, 3.0);
        assert!(!is_unfinished_take(block.path()));

        let mut w = wav_header(0);
        w.resize(w.len() + 22050 * 4, 0);
        std::fs::write(take.join("sound.wav"), w).unwrap();
        assert!(is_unfinished_take(block.path()));

        // No wav at all (OBS, no sound): never judged.
        let empty = Scratch::new("take_length_unfinished_empty");
        assert!(!is_unfinished_take(empty.path()));
    }

    fn bmp_take(take: &Path, frames: usize, audio_secs: f64) {
        let stream = take.join("all");
        std::fs::create_dir_all(&stream).unwrap();
        for i in 0..frames {
            std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
        }
        std::fs::write(take.join("sound.wav"), wav(audio_secs)).unwrap();
    }

    #[test]
    fn a_frame_sequence_is_checked_inside_hlaes_take_folder() {
        let block = Scratch::new("take_length_bmp");
        // 30 frames at 10 fps: 3 s of video against 10 s of audio.
        bmp_take(&block.path().join("take0000"), 30, 10.0);
        assert_eq!(
            short_take(block.path(), 10, None),
            Some(PartialTake {
                cause: PartialCause::StoppedEarly,
                video_secs: Some(3.0),
                audio_secs: Some(10.0),
                against: MeasuredAgainst::Sound,
            })
        );
        // No capture rate: not judged.
        assert_eq!(short_take(block.path(), 0, None), None);

        let whole = Scratch::new("take_length_bmp_whole");
        bmp_take(&whole.path().join("take0000"), 30, 3.0);
        assert_eq!(short_take(whole.path(), 10, None), None);
    }

    /// HLAE writes each stream with an FFmpeg of its own: a HUD stream that
    /// stopped early leaves the picture whole and ends the HUD's video early.
    #[test]
    fn a_take_is_as_long_as_its_shortest_stream() {
        let block = Scratch::new("take_length_hud_stopped");
        let take = block.path().join("take0000");
        bmp_take(&take, 100, 10.0);
        let hud = |name: &str, frames: usize| {
            let stream = take.join(name);
            std::fs::create_dir_all(&stream).unwrap();
            for i in 0..frames {
                std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
            }
        };
        hud("hudcolor", 100);
        hud("hudalpha", 97);
        assert_eq!(short_take(block.path(), 10, None), None);
        std::fs::remove_dir_all(take.join("hudalpha")).unwrap();
        hud("hudalpha", 40);
        assert_eq!(
            short_take(block.path(), 10, None).and_then(|s| s.video_secs),
            Some(4.0)
        );
        // One with no frames at all: the take still has a picture, so it
        // stopped early rather than holds no frames.
        std::fs::remove_dir_all(take.join("hudalpha")).unwrap();
        let mut avi = b"RIFF\0\0\0\0AVI ".to_vec();
        avi.extend_from_slice(&[0u8; 64]);
        std::fs::create_dir_all(take.join("hudalpha")).unwrap();
        std::fs::write(take.join("hudalpha").join("video.avi"), avi).unwrap();
        assert_eq!(
            short_take(block.path(), 10, None).map(|s| (s.cause, s.video_secs)),
            Some((PartialCause::StoppedEarly, Some(0.0)))
        );
        // A stream that can't be counted says nothing, as before.
        std::fs::remove_dir_all(take.join("hudalpha")).unwrap();
        std::fs::create_dir_all(take.join("extra")).unwrap();
        std::fs::write(take.join("extra").join("video.mp4"), b"not counted").unwrap();
        assert_eq!(short_take(block.path(), 10, None), None);
    }

    /// An AVI as far as the frame count is read, with `size` bytes after it.
    fn avi(frames: u32, size: usize) -> Vec<u8> {
        let mut avih = [0u8; 56];
        avih[16..20].copy_from_slice(&frames.to_le_bytes());
        let head = [&b"RIFF\0\0\0\0AVI avih"[..], &56u32.to_le_bytes(), &avih].concat();
        [head, vec![0; size]].concat()
    }

    #[test]
    fn a_take_whose_picture_is_still_being_closed_is_not_cut_short() {
        let block = Scratch::new("take_length_closing");
        let take = block.path().join("take0000");
        bmp_take(&take, 0, 3.0);
        for (stream, frames) in [("all", 0), ("hudcolor", 30), ("hudalpha", 30)] {
            std::fs::create_dir_all(take.join(stream)).unwrap();
            std::fs::write(take.join(stream).join("video.avi"), avi(frames, 9)).unwrap();
        }
        let video = take.join("all").join("video.avi");
        let judge = |_| short_take(block.path(), 10, None);
        // Each look at its size finds the next of `steps` written: the frames
        // in the header and the bytes after it.
        let look = |steps: &[(u32, usize)], limit: Duration| {
            std::fs::write(&video, avi(0, 9)).unwrap();
            let steps = std::cell::RefCell::new(steps.iter());
            let bytes = |_| {
                if let Some(&(frames, size)) = steps.borrow_mut().next() {
                    std::fs::write(&video, avi(frames, size)).unwrap();
                }
                std::fs::metadata(&video).unwrap().len()
            };
            let short = vec![(0, judge(0).expect("0 frames in its header"))];
            still_short(short, judge, bytes, Duration::from_millis(1), limit)
        };
        let long = Duration::from_secs(60);
        let closing = [(0, 1000), (0, 2000), (0, 3000), (0, 4000), (30, 5000)];
        // Still growing at the limit: what it is then counts.
        assert_eq!(look(&closing, Duration::ZERO).len(), 1);
        // Its writer is gone: short as soon as its files stand still.
        assert_eq!(look(&closing[..4], long).len(), 1);
        assert_eq!(look(&closing, long), []);
    }

    /// A plan `secs` long, recorded at real time.
    fn plan(secs: f64) -> TakePlan {
        TakePlan {
            length_secs: secs,
            kill_offsets_secs: Vec::new(),
            sped_up: Vec::new(),
            lead_secs: None,
            kills: Vec::new(),
        }
    }

    /// A frame sequence HLAE wrote with its sound off (#2300).
    fn no_sound_bmp_take(take: &Path, frames: usize) {
        let stream = take.join("all");
        std::fs::create_dir_all(&stream).unwrap();
        for i in 0..frames {
            std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
        }
    }

    /// #2300: with no sound to measure, a take is held to its plan, and
    /// says so.
    #[test]
    fn a_take_with_no_sound_is_checked_against_its_plan() {
        let block = Scratch::new("take_length_silent_plan");
        // 30 frames at 10 fps: 3 s of video against a 10 s plan.
        no_sound_bmp_take(&block.path().join("take0000"), 30);
        assert_eq!(
            short_take(block.path(), 10, Some(&plan(10.0))),
            Some(PartialTake {
                cause: PartialCause::StoppedEarly,
                video_secs: Some(3.0),
                audio_secs: Some(10.0),
                against: MeasuredAgainst::Plan,
            })
        );
        // Within the slack of a 3.2 s plan: whole.
        assert_eq!(short_take(block.path(), 10, Some(&plan(3.2))), None);
        // Longer than the plan is never short.
        assert_eq!(short_take(block.path(), 10, Some(&plan(1.0))), None);
    }

    /// #2300 with #2014: a no-sound take whose AVI was never finalised
    /// holds no frames, and says how long its plan was; with no plan, how
    /// long it should run is unknown.
    #[test]
    fn a_take_with_no_frames_and_no_sound_is_held_to_its_plan() {
        let block = Scratch::new("take_length_no_frames_plan");
        unfinalised_avi_take(&block.path().join("take0000"));
        assert_eq!(
            short_take(block.path(), 60, Some(&plan(10.0))),
            Some(PartialTake {
                cause: PartialCause::NoFrames,
                video_secs: Some(0.0),
                audio_secs: Some(10.0),
                against: MeasuredAgainst::Plan,
            })
        );
        assert_eq!(
            short_take(block.path(), 60, None),
            Some(PartialTake {
                cause: PartialCause::NoFrames,
                video_secs: Some(0.0),
                audio_secs: None,
                against: MeasuredAgainst::Sound,
            })
        );
    }

    /// A take whose wav can't be read still has sound: it is not held to
    /// the plan in its place, so unread sound never marks it partial.
    #[test]
    fn a_take_whose_wav_cant_be_read_is_not_held_to_the_plan() {
        let block = Scratch::new("take_length_unread_wav");
        let take = block.path().join("take0000");
        // 30 frames at 10 fps: 3 s of video, which a 10 s plan would call short.
        no_sound_bmp_take(&take, 30);
        std::fs::write(take.join("sound.wav"), b"not a wav header at all").unwrap();
        assert_eq!(short_take(block.path(), 10, Some(&plan(10.0))), None);
    }

    /// A take with sound is measured against its sound, never the plan, even
    /// when the plan says it should be longer.
    #[test]
    fn a_take_with_sound_is_never_held_to_the_plan() {
        let block = Scratch::new("take_length_sound_not_plan");
        bmp_take(&block.path().join("take0000"), 30, 3.0);
        assert_eq!(short_take(block.path(), 10, Some(&plan(10.0))), None);
    }

    #[test]
    fn a_take_with_no_countable_stream_or_no_audio_is_not_judged() {
        // An OBS take: its MP4's frames aren't counted.
        let block = Scratch::new("take_length_obs");
        let stream = block.path().join("take0000").join("all");
        std::fs::create_dir_all(&stream).unwrap();
        std::fs::write(stream.join("video.mp4"), b"not counted").unwrap();
        assert_eq!(short_take(block.path(), 60, Some(&plan(10.0))), None);
        // Frames but no audio, and no plan to hold them to.
        let silent = Scratch::new("take_length_no_wav");
        let stream = silent.path().join("take0000").join("all");
        std::fs::create_dir_all(&stream).unwrap();
        std::fs::write(stream.join("00000.bmp"), b"bmp").unwrap();
        assert_eq!(short_take(silent.path(), 60, None), None);
        // Nothing there at all.
        let empty = Scratch::new("take_length_empty");
        assert_eq!(short_take(empty.path(), 60, Some(&plan(10.0))), None);
    }

    #[test]
    fn an_avi_never_finalised_counts_as_no_video() {
        let block = Scratch::new("take_length_avi");
        let take = block.path().join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        // A RIFF AVI whose header was never filled in.
        let mut avi = b"RIFF\0\0\0\0AVI ".to_vec();
        avi.extend_from_slice(&[0u8; 64]);
        std::fs::write(take.join("all").join("video.avi"), avi).unwrap();
        std::fs::write(take.join("sound.wav"), wav(4.0)).unwrap();
        assert_eq!(
            short_take(block.path(), 300, None).map(|s| s.video_secs),
            Some(Some(0.0))
        );
    }

    /// An AVI whose header was never filled in (HLAE's FFmpeg cut off).
    fn unfinalised_avi_take(take: &Path) {
        std::fs::create_dir_all(take.join("all")).unwrap();
        let mut avi = b"RIFF\0\0\0\0AVI ".to_vec();
        avi.extend_from_slice(&[0u8; 64]);
        std::fs::write(take.join("all").join("video.avi"), avi).unwrap();
    }

    /// #2014, the owner's step 20b: the drive pulled a second into the clip
    /// left an AVI never finalised and a wav with no sound in it yet (or
    /// none at all). Both lengths read 0, which used to pass as whole.
    #[test]
    fn a_take_with_no_frames_is_short_whatever_its_audio() {
        let block = Scratch::new("take_length_no_frames_empty_wav");
        let take = block.path().join("take0000");
        unfinalised_avi_take(&take);
        std::fs::write(take.join("sound.wav"), wav_header(0)).unwrap();
        assert_eq!(
            short_take(block.path(), 60, None),
            Some(PartialTake {
                cause: PartialCause::NoFrames,
                video_secs: Some(0.0),
                audio_secs: Some(0.0),
                against: MeasuredAgainst::Sound,
            })
        );
        // A wav too short to hold a header, and no wav at all.
        std::fs::write(take.join("sound.wav"), b"RIFF").unwrap();
        assert!(short_take(block.path(), 60, None).is_some());
        std::fs::remove_file(take.join("sound.wav")).unwrap();
        assert!(short_take(block.path(), 60, None).is_some());
        // Sound under the half-second floor: short by its frames, not its
        // length against them.
        std::fs::write(take.join("sound.wav"), wav(0.3)).unwrap();
        assert_eq!(
            short_take(block.path(), 60, None).map(|s| (s.cause, s.audio_secs)),
            Some((PartialCause::NoFrames, Some(0.3)))
        );
    }

    /// `take`'s frames and a wav of `secs` of sound whose `data` size was
    /// never filled in: HLAE's stop never reached it.
    fn cut_off_bmp_take(take: &Path, frames: usize, secs: f64) {
        bmp_take(take, frames, secs);
        let mut w = wav_header(0);
        w.resize(w.len() + (secs * 22050.0 * 4.0) as usize, 0);
        std::fs::write(take.join("sound.wav"), w).unwrap();
    }

    /// #2014: a drive that went and came back mid-clip,
    /// with no look seeing it, left frames (an AVI cut past 1 GB reads 174
    /// of them) beside a wav HLAE never finished: cut off.
    #[test]
    fn a_take_whose_wav_was_never_finished_is_cut_off_whatever_its_frames() {
        let cut = Scratch::new("take_length_cut_off");
        cut_off_bmp_take(&cut.path().join("take0000"), 30, 3.0);
        assert_eq!(
            cut_off_take(cut.path(), 10),
            Some(PartialTake {
                cause: PartialCause::CutOff,
                video_secs: Some(3.0),
                audio_secs: Some(3.0),
                against: MeasuredAgainst::Sound,
            })
        );
    }

    #[test]
    fn a_wav_cut_inside_its_header_is_cut_off() {
        let cut = Scratch::new("take_length_cut_off_header");
        let take = cut.path().join("take0000");
        bmp_take(&take, 30, 3.0);
        std::fs::write(take.join("sound.wav"), b"").unwrap();
        assert_eq!(
            cut_off_take(cut.path(), 10).map(|p| p.cause),
            Some(PartialCause::CutOff)
        );
    }

    #[test]
    fn a_whole_take_is_not_cut_off() {
        let whole = Scratch::new("take_length_not_cut_off");
        bmp_take(&whole.path().join("take0000"), 30, 3.0);
        assert_eq!(cut_off_take(whole.path(), 10), None);
    }

    /// A take with no sound file (OBS, sound off), or one with no sound
    /// after its header, proves nothing: never cut off by its files.
    #[test]
    fn a_take_without_sound_is_never_cut_off() {
        let silent = Scratch::new("take_length_cut_off_silent");
        let take = silent.path().join("take0000");
        bmp_take(&take, 30, 3.0);
        std::fs::write(take.join("sound.wav"), wav_header(0)).unwrap();
        assert_eq!(cut_off_take(silent.path(), 10), None);
        std::fs::remove_file(take.join("sound.wav")).unwrap();
        assert_eq!(cut_off_take(silent.path(), 10), None);
    }

    /// An AGR take as HLAE leaves it: the `.agr` in the block, its sound
    /// in `take0000/sound.wav` beside an empty stream folder, and no video
    /// frames to count.
    fn agr_take(block: &Path, sound: Vec<u8>) {
        std::fs::write(block.join("chain_01_b0.agr"), b"afxGameRecord").unwrap();
        let take = block.join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(take.join("sound.wav"), sound).unwrap();
    }

    /// An AGR take has a sound file, so HLAE never finishing it cuts the
    /// take off, its video length unknown.
    #[test]
    fn an_agr_take_whose_wav_was_never_finished_is_cut_off() {
        let block = Scratch::new("take_length_agr_cut_off");
        let mut w = wav_header(0);
        w.resize(w.len() + 3 * 22050 * 4, 0);
        agr_take(block.path(), w);
        assert_eq!(
            cut_off_take(block.path(), 10),
            Some(PartialTake {
                cause: PartialCause::CutOff,
                video_secs: None,
                audio_secs: Some(3.0),
                against: MeasuredAgainst::Sound,
            })
        );
    }

    /// A whole AGR take is not cut off.
    #[test]
    fn a_whole_agr_take_is_not_cut_off() {
        let block = Scratch::new("take_length_agr_whole");
        agr_take(block.path(), wav(3.0));
        assert_eq!(cut_off_take(block.path(), 10), None);
    }

    /// An AGR take whose sound the batch's end moved beside its `.agr` is
    /// still judged by it there.
    #[test]
    fn an_agr_take_whose_sound_was_moved_is_still_judged() {
        let block = Scratch::new("take_length_agr_moved");
        let mut w = wav_header(0);
        w.resize(w.len() + 3 * 22050 * 4, 0);
        agr_take(block.path(), w);
        let take = block.path().join("take0000");
        std::fs::rename(take.join("sound.wav"), block.path().join("chain_01_b0.wav")).unwrap();
        assert_eq!(
            cut_off_take(block.path(), 10).map(|p| p.cause),
            Some(PartialCause::CutOff)
        );
    }

    /// A sound file HLAE never finished says why the take is partial, so it
    /// is named before a video short of that sound.
    #[test]
    fn a_cut_off_take_is_cut_off_before_it_is_short() {
        let short = Scratch::new("take_length_judge_short");
        // 5 frames at 10 fps against 3 s of unfinished sound.
        cut_off_bmp_take(&short.path().join("take0000"), 5, 3.0);
        assert_eq!(
            partial_take(short.path(), 10, None, true).map(|p| p.cause),
            Some(PartialCause::CutOff)
        );
        // The same video against finished sound stopped early.
        bmp_take(&short.path().join("take0000"), 5, 3.0);
        assert_eq!(
            partial_take(short.path(), 10, None, true).map(|p| p.cause),
            Some(PartialCause::StoppedEarly)
        );
    }

    /// The first 256 bytes of the AVI the owner's step 47 on #2020 left
    /// (56,885,248 bytes, 2560x1440): HLAE's FFmpeg never came back to fill
    /// in its RIFF size (all ones), `avih`'s total frames or `strh`'s
    /// length, so it reads no frames.
    const STEP_47_AVI_HEAD: &str = concat!(
        "52494646ffffffff415649204c495354481200006864726c6176696838000000",
        "1a410000a8610000000000001009000000000000000000000100000000001000",
        "000a0000a0050000000000000000000000000000000000004c495354f0100000",
        "7374726c737472683800000076696473554c5247000000000000000000000000",
        "010000003c000000000000000000000000001000ffffffff0000000000000000",
        "000aa005737472663800000038000000000a0000a005000001001800554c5247",
        "00c0a80000000000000000000000000000000000f00000010000011804000000",
        "0100000b4a554e4b181000000400000000000000303064630000000000000000",
    );

    fn hex_bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    /// The take the owner's step 47 on #2020 left: a stick pulled 2 s into
    /// the batch's last clip and back 1 s after it stopped left a 135,168-byte
    /// `sound.wav` whose `data` size is 0 (1.53 s of sound after its header)
    /// beside an AVI whose header was never finished. It was named "holds no
    /// video frames"; the unfinished sound file is why, so it is cut off.
    #[test]
    fn the_step_47_take_is_cut_off_not_without_frames() {
        let block = Scratch::new("take_length_step_47");
        let take = block.path().join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        let head = hex_bytes(STEP_47_AVI_HEAD);
        assert_eq!(head.len(), 256);
        std::fs::write(take.join("all").join("video.avi"), &head).unwrap();
        let mut w = wav_header(0);
        w.resize(135_168, 0);
        std::fs::write(take.join("sound.wav"), w).unwrap();

        let p = partial_take(block.path(), 60, None, false).unwrap();
        assert_eq!(p.cause, PartialCause::CutOff);
        assert_eq!(p.video_secs, Some(0.0));
        assert_eq!(
            p.audio_secs.map(|s| (s * 100.0).round() / 100.0),
            Some(1.53)
        );
    }

    /// No frames stays the name for a take whose sound file HLAE did finish.
    #[test]
    fn a_take_with_finished_sound_and_no_frames_has_no_frames() {
        let block = Scratch::new("take_length_no_frames_finished");
        let take = block.path().join("take0000");
        std::fs::create_dir_all(take.join("all")).unwrap();
        std::fs::write(
            take.join("all").join("video.avi"),
            hex_bytes(STEP_47_AVI_HEAD),
        )
        .unwrap();
        std::fs::write(take.join("sound.wav"), wav(1.5)).unwrap();
        assert_eq!(
            partial_take(block.path(), 60, None, false).map(|p| p.cause),
            Some(PartialCause::NoFrames)
        );
    }

    /// A take its sound file shows cut off keeps that cause when its drive
    /// was also seen gone: the files say more.
    #[test]
    fn a_cut_off_take_is_cut_off_before_its_drive_went() {
        let cut = Scratch::new("take_length_judge_cut");
        cut_off_bmp_take(&cut.path().join("take0000"), 30, 3.0);
        assert_eq!(
            partial_take(cut.path(), 10, None, true).map(|p| p.cause),
            Some(PartialCause::CutOff)
        );
    }

    /// A take its files prove nothing about is partial only when its drive
    /// was seen gone, and a whole one never is.
    #[test]
    fn a_take_is_judged_by_its_drive_only_when_it_went() {
        let silent = Scratch::new("take_length_judge_went");
        let take = silent.path().join("take0000");
        bmp_take(&take, 30, 3.0);
        std::fs::write(take.join("sound.wav"), wav_header(0)).unwrap();
        assert_eq!(partial_take(silent.path(), 10, None, false), None);
        assert_eq!(
            partial_take(silent.path(), 10, None, true).map(|p| p.cause),
            Some(PartialCause::DriveWent)
        );
        let whole = Scratch::new("take_length_judge_whole");
        bmp_take(&whole.path().join("take0000"), 30, 3.0);
        assert_eq!(partial_take(whole.path(), 10, None, true), None);
    }

    /// #2014: a take whose drive went away while it was written passes only
    /// when its own files show it whole.
    #[test]
    fn a_take_whose_drive_went_is_whole_only_when_its_files_show_it() {
        let whole = Scratch::new("take_length_confirmed_whole");
        bmp_take(&whole.path().join("take0000"), 30, 3.0);
        assert_eq!(unconfirmed_take(whole.path(), 10), None);

        // The same frames, the wav's size never filled in: the writer was
        // cut off at the same moment as the video.
        let cut = Scratch::new("take_length_unconfirmed_wav");
        cut_off_bmp_take(&cut.path().join("take0000"), 30, 3.0);
        assert_eq!(
            unconfirmed_take(cut.path(), 10),
            Some(PartialTake {
                cause: PartialCause::DriveWent,
                video_secs: Some(3.0),
                audio_secs: Some(3.0),
                against: MeasuredAgainst::Sound,
            })
        );

        // No wav, an AVI never finalised, an OBS take: none can be shown whole.
        let silent = Scratch::new("take_length_unconfirmed_no_wav");
        let stream = silent.path().join("take0000").join("all");
        std::fs::create_dir_all(&stream).unwrap();
        std::fs::write(stream.join("00000.bmp"), b"bmp").unwrap();
        assert!(unconfirmed_take(silent.path(), 10).is_some());
        let avi = Scratch::new("take_length_unconfirmed_avi");
        unfinalised_avi_take(&avi.path().join("take0000"));
        std::fs::write(avi.path().join("take0000").join("sound.wav"), wav(3.0)).unwrap();
        assert!(unconfirmed_take(avi.path(), 10).is_some());
        let obs = Scratch::new("take_length_unconfirmed_obs");
        let stream = obs.path().join("take0000").join("all");
        std::fs::create_dir_all(&stream).unwrap();
        std::fs::write(stream.join("video.mp4"), b"not counted").unwrap();
        assert!(unconfirmed_take(obs.path(), 10).is_some());
        // Short against its own sound, and no capture rate.
        let short = Scratch::new("take_length_unconfirmed_short");
        bmp_take(&short.path().join("take0000"), 10, 3.0);
        assert!(unconfirmed_take(short.path(), 10).is_some());
    }

    /// Review finding 37: with no capture rate the frames are not seconds.
    #[test]
    fn a_take_with_no_capture_rate_reports_no_video_length() {
        let whole = Scratch::new("take_length_unconfirmed_no_rate");
        bmp_take(&whole.path().join("take0000"), 30, 3.0);
        assert_eq!(
            unconfirmed_take(whole.path(), 0),
            Some(PartialTake {
                cause: PartialCause::DriveWent,
                video_secs: None,
                audio_secs: Some(3.0),
                against: MeasuredAgainst::Sound,
            })
        );
    }

    /// The live check (#1105): `DS_SHORT_TAKE_FULL` and
    /// `DS_SHORT_TAKE_TRUNCATED` name two block folders of the same 300 fps
    /// clip, whole and with its video cut.
    #[test]
    #[ignore = "needs a real take: set DS_SHORT_TAKE_FULL and DS_SHORT_TAKE_TRUNCATED"]
    fn a_real_take_and_its_truncated_copy() {
        let folder = |name: &str| {
            PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
        };
        let (full, cut) = (
            folder("DS_SHORT_TAKE_FULL"),
            folder("DS_SHORT_TAKE_TRUNCATED"),
        );
        for (name, block) in [("full", &full), ("truncated", &cut)] {
            let take = block.join("take0000");
            println!(
                "{name}: {:?} frames, audio {:?} s, short: {:?}",
                super::super::scanner::take_frame_count(&take),
                super::super::scanner::take_wav(&take).and_then(|w| wav_seconds(&w)),
                short_take(block, 300, None)
            );
        }
        assert_eq!(short_take(&full, 300, None), None);
        assert!(short_take(&cut, 300, None).is_some());
    }
}
