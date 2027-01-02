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
use crate::obs::take_state::{PartialTake, partial_take};

/// How much shorter than its audio a take's video may be and still count as
/// whole: a tenth, and never less than half a second, so a frame or two at
/// either end of a short clip never trips it. A video that stopped early is
/// short by far more (the #885 live test: 1.83 s of 10 s).
pub const SHORT_SHARE: f64 = 0.1;
pub const SHORT_MIN_SECONDS: f64 = 0.5;

/// A take whose video stops well before it should, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShortTake {
    pub video_secs: f64,
    /// How long the video should run: its audio's length, or the plan's for
    /// a take with no sound (#2300). Sent as `audio_secs`, the name the
    /// Capture tab's Last Batch reads.
    #[serde(rename = "audio_secs")]
    pub expected_secs: f64,
    /// Which of the two `expected_secs` is.
    pub against: MeasuredAgainst,
}

/// What a take's video length is measured against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// The take under `block_folder` (or the take folder itself) checked
/// against its own audio, or against `plan` (the batch's plan for the
/// block) when it has no wav (#2300), its video counted at `capture_fps`
/// frames a second. `None` when it's whole or either length is unknown: an
/// OBS take (audio inside a video whose frames aren't counted), an AGR take,
/// no wav and no plan, or no capture rate.
pub fn short_take(
    block_folder: &Path,
    capture_fps: i32,
    plan: Option<&TakePlan>,
) -> Option<ShortTake> {
    if capture_fps <= 0 {
        return None;
    }
    take_folders(block_folder).into_iter().find_map(|folder| {
        // The shortest stream: HLAE writes each with an FFmpeg of its own, and
        // a HUD stream that stopped alone ends the HUD's video early.
        let frames = super::scanner::stream_frame_counts(&folder)
            .into_iter()
            .min()?;
        let (expected_secs, against) = expected_length(&folder, plan)?;
        let video_secs = frames as f64 / f64::from(capture_fps);
        is_short(video_secs, expected_secs).then_some(ShortTake {
            video_secs,
            expected_secs,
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
    mut short: Vec<(usize, ShortTake)>,
    judge: impl Fn(usize) -> Option<ShortTake>,
    bytes: impl Fn(usize) -> u64,
    every: Duration,
    limit: Duration,
) -> Vec<(usize, ShortTake)> {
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

/// How long the take in `folder` should run, in seconds: its wav's length,
/// or the plan's video length when it has no wav. A wav whose header can't
/// be read is not passed over for the plan: that take has sound, unread.
fn expected_length(folder: &Path, plan: Option<&TakePlan>) -> Option<(f64, MeasuredAgainst)> {
    match super::scanner::take_wav(folder) {
        Some(wav) => wav_seconds(&wav).map(|secs| (secs, MeasuredAgainst::Sound)),
        None => plan.map(|plan| (plan.video_length_secs(), MeasuredAgainst::Plan)),
    }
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
/// recording stops, so a size still unset with sound after the header means
/// the game or HLAE ended mid-clip. Its video stops at the same moment, so
/// [`short_take`] can't tell; this is how a batch nobody watched end tells
/// a partial take from a whole one without the batch's markers (#20, live:
/// a game killed 10 s into a 27 s clip left `data` = 0 over 0.9 MB of
/// sound). `false` without a wav (OBS, AGR).
pub fn is_unfinished_take(block_folder: &Path) -> bool {
    take_folders(block_folder).into_iter().any(|folder| {
        super::scanner::take_wav(&folder)
            .and_then(|wav| read_wav_header(&wav))
            .is_some_and(|(buf, file_len)| wav_unfinished_in(&buf, file_len))
    })
}

/// Why the take at `take_folder` is not the whole clip, whichever mode
/// captured it: what OBS mode recorded beside it (#2110), or a sound file
/// never finished. `None` for a whole take. Reads that file and the sound
/// file's header.
pub fn why_partial(take_folder: &Path) -> Option<PartialTake> {
    partial_take(take_folder)
        .or_else(|| is_unfinished_take(take_folder).then_some(PartialTake::SoundUnfinished))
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

/// Whether a wav's `data` size was never filled in while sound follows its
/// header.
fn wav_unfinished_in(buf: &[u8], file_len: u64) -> bool {
    data_chunk_in(buf).is_some_and(|chunk| {
        let after = file_len.saturating_sub(chunk.body as u64);
        after > 0 && chunk.size_unset(after)
    })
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
        assert!(wav_unfinished_in(&w, w.len() as u64));
        // A size past the end of the file: cut off after it was written.
        let mut w = wav_header(22050 * 4 * 10);
        w.resize(header + 22050 * 4, 0);
        assert!(wav_unfinished_in(&w, w.len() as u64));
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
    fn a_finished_or_empty_wav_is_not_unfinished() {
        let w = wav(2.5);
        assert!(!wav_unfinished_in(&w, w.len() as u64));
        // Nothing after the header: no sound was ever written.
        let w = wav_header(0);
        assert!(!wav_unfinished_in(&w, w.len() as u64));
        assert!(!wav_unfinished_in(b"RIFF\0\0\0\0AVI ", 12));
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

        // No wav at all (OBS, AGR): never judged.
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
            Some(ShortTake {
                video_secs: 3.0,
                expected_secs: 10.0,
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
            short_take(block.path(), 10, None).map(|s| s.video_secs),
            Some(4.0)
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
            Some(ShortTake {
                video_secs: 3.0,
                expected_secs: 10.0,
                against: MeasuredAgainst::Plan,
            })
        );
        // Within the slack of a 3.2 s plan: whole.
        assert_eq!(short_take(block.path(), 10, Some(&plan(3.2))), None);
        // Longer than the plan is never short.
        assert_eq!(short_take(block.path(), 10, Some(&plan(1.0))), None);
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
            Some(0.0)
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
