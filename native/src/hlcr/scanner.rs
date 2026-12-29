use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use walkdir::WalkDir;

mod media_probe;
pub(crate) mod mov_probe;
use media_probe::{avi_dimensions, avi_frame_count, read_bmp_dimensions, video_has_audio};

/// An AVI's frame rate from its header, `(rate, scale)`: see
/// `media_probe::avi_frame_rate`. For the renderer's segmented renders
/// (#1451).
pub(crate) fn avi_frame_rate(path: &Path) -> Option<(u32, u32)> {
    media_probe::avi_frame_rate(path)
}

/// An AVI's frame count from its header: see `media_probe::avi_frame_count`.
/// For checking a segmented render's joined clip (#1451).
pub(crate) fn avi_video_frames(path: &Path) -> Option<usize> {
    avi_frame_count(path)
}

/// A MOV's or MP4's frame count from its index: see `mov_probe::video_track`.
pub(crate) fn mov_video_frames(path: &Path) -> Option<usize> {
    mov_probe::video_track(path).map(|track| track.frames)
}

/// What a clip's frames are. Saved renders and settings spell it `"single"`
/// and `"hud_only"`; a spelling this build does not know reads as `single`,
/// as the text comparisons it replaces did. It is saved back as `"single"`,
/// so the row's `take_key` (a hash of the spelling) then changes, and
/// segment folders a half-done render left for it are no longer found.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum ClipType {
    /// A take's HUD-only stream: colour frames plus an alpha half.
    HudOnly,
    /// An ordinary take, with its game frames and sound.
    #[serde(other)]
    Single,
}

impl ClipType {
    /// The spelling on disk and in logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HudOnly => "hud_only",
            Self::Single => "single",
        }
    }
}

impl std::fmt::Display for ClipType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ClipData {
    pub take_folder: String,
    pub clip_type: ClipType,
    pub img_folder: String,
    /// The wav to mux in, relative to `take_folder`. `None` for an OBS take:
    /// its audio is already muxed into `video_file`, so there is nothing to
    /// mux — `run_render_job` branches on this rather than trusting a wav is
    /// always there. `None` too for a take with no sound ([`Self::has_no_sound`]),
    /// which gets a silent track instead.
    pub wav_file: Option<String>,
    pub base_name: String,
    pub frame_count: usize,
    /// Frame resolution — `0` means unknown (e.g. an autosave-recovered stub
    /// that never had a real scan, or a stream whose dimensions couldn't be
    /// read). Used by `run_render_job`'s JIT drive-reservation estimate, not
    /// by the encode itself (FFmpeg reads the actual frame dimensions
    /// straight off the source). `#[serde(default)]` so autosaves written
    /// before this existed keep loading.
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    pub date: String,
    /// The video file inside `img_folder`, when the take was captured through
    /// `mirv_movie_ffmpeg` instead of as a frame sequence. `None` is a BMP take.
    ///
    /// `#[serde(default)]` because render autosaves written before this existed
    /// have to keep loading — a recovered batch must not fail on a field that
    /// was not there when it was saved.
    #[serde(default)]
    pub video_file: Option<String>,
    /// For a `hud_only` clip, the stream folder holding the alpha half of the
    /// pair — `img_folder` is the colour half. `None` on every other clip type.
    ///
    /// The renderer used to derive this by appending the literal `hudalpha`,
    /// which only works while HLAE spells the folder exactly that way. Carrying
    /// the name the scanner actually saw on disk means the renderer is told its
    /// partner rather than guessing it, and is the one piece of the standalone
    /// HLCR's design (see `docs/archive/render_studio_hlcr_parity.md`) that does not
    /// depend on frame counts.
    ///
    /// `#[serde(default)]` for the same reason as `video_file`: autosaves
    /// written before this field existed must keep loading.
    #[serde(default)]
    pub alpha_folder: Option<String>,
    /// The highlight's clip name (#441), which the finished file is named
    /// after. Set by Render Studio's queue from the project; `None` for a take
    /// no loaded project knows, which keeps the `<demo>_<take>` name.
    #[serde(default)]
    pub clip_name: Option<String>,
    /// Why the take is not the whole clip, from the OBS state beside it
    /// (`obs::take_state::PartialTake`, #2110): a late start, a failed stop,
    /// a recording Studio never saw stop, a state file that can't be read, or
    /// a clip the batch's end cut (#2115).
    /// The Render tab marks the row, and take cleanup never deletes the take
    /// by itself. Read by the scan; `None` for a whole take and every other
    /// mode's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<crate::obs::take_state::PartialTake>,
    /// The take has no sound at all (#2300): HLAE wrote it with
    /// `mirv_movie_export_sound` off, so there is no wav beside its streams
    /// and its pictures carry none. The render adds a silent track, so the
    /// clip still has one; Skip is offered only for a finished picture (any
    /// other copy would have no sound track), and the Render tab marks the row. `false` for every
    /// other take, `wav_file: None` included (an OBS take's sound is in its
    /// video), and in autosaves written before this existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_no_sound: bool,
    /// The take's picture was recorded finished (#1863,
    /// `CaptureCodec::records_finished_picture`), so it only needs its sound
    /// added: a scan queues it with Skip on. `false` in older autosaves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub finished_picture: bool,
}

/// Whether a clip is eligible for "Skip (keep original)" — nothing encodes
/// it: an OBS take's `video_file` is copied into the export pool as it is, and
/// a finished picture ([`ClipData::finished_picture`]) only gets its sound.
///
/// Shared between the Tauri layer's per-job toggle gate
/// (`studio/src-tauri/src/render_manager.rs`'s `skip_available`) and
/// `run_render_job`'s own admission check, so the two can never quietly drift
/// apart about which clips qualify — the same reason `is_renderable_take` is
/// shared between the capture and render sides.
pub fn clip_is_skip_eligible(clip: &ClipData) -> bool {
    let has_its_own_sound = clip.clip_type != ClipType::HudOnly
        && clip.wav_file.is_none()
        && !clip.has_no_sound
        && clip.video_file.is_some();
    has_its_own_sound || clip.finished_picture
}

/// The file `mirv_movie_ffmpeg` is told to write, per stream. Also what the
/// scanner looks for to tell a video take from a frame sequence, so the two
/// cannot drift apart.
pub const VIDEO_FILE: &str = "video.avi";

/// The file a codec that records the finished picture writes instead
/// (#1863). Another name than [`VIDEO_FILE`], so what is on disk says which it
/// is, also in a take whose settings nobody recorded; MP4, which holds HEVC as
/// editors expect it.
pub const FINISHED_VIDEO_FILE: &str = "video.mp4";

/// `.wav` files sitting directly in a take folder, sorted case-insensitively
/// so take selection is deterministic.
fn collect_wav_files(take_folder: &Path) -> Vec<String> {
    let mut wav_files = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(take_folder) {
        for sub_entry in read_dir.flatten() {
            if let Ok(file_type) = sub_entry.file_type()
                && file_type.is_file()
            {
                let path = sub_entry.path();
                if let Some(ext) = path.extension()
                    && ext.to_string_lossy().to_lowercase() == "wav"
                    && let Some(name) = path.file_name()
                {
                    wav_files.push(name.to_string_lossy().into_owned());
                }
            }
        }
    }
    wav_files.sort_by_key(|a| a.to_lowercase());
    wav_files
}

/// Immediate subdirectories of a take folder that hold one capture stream —
/// either an HLAE frame sequence, identified by its `00000.bmp` first frame, or
/// a single video written by `mirv_movie_ffmpeg`.
///
/// Both land in the same place: `<take0000>/<stream>/`, where `<stream>` is
/// `all`, `hudcolor`, `hudalpha` and so on. Measured against a real capture —
/// FFmpeg mode changes what is inside the stream folder and nothing else about
/// the layout.
fn collect_image_folders(take_folder: &Path) -> Vec<PathBuf> {
    let mut image_folders = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(take_folder) {
        for sub_entry in read_dir.flatten() {
            if let Ok(file_type) = sub_entry.file_type() {
                let path = sub_entry.path();
                if file_type.is_dir()
                    && (path.join("00000.bmp").exists() || stream_video_path(&path).is_some())
                {
                    image_folders.push(path);
                }
            }
        }
    }
    image_folders
}

/// Containers a stream folder's video may be in.
///
/// `mirv_movie_ffmpeg` writes `video.avi` because that is what the pipeline
/// asks it for. OBS writes whatever container the user's OBS settings name —
/// the install this was developed against defaults to `hybrid_mp4` — and its
/// output keeps the extension it was written with rather than being renamed,
/// since a file that lies about its own container breaks every tool that reads
/// it afterwards.
const VIDEO_EXTENSIONS: &[&str] = &["avi", "mp4", "mkv", "mov"];

/// The video inside a stream folder, whatever container it is in.
pub(crate) fn stream_video_path(folder: &Path) -> Option<PathBuf> {
    // `video.avi` first so an HLAE take resolves without touching the disk
    // more than once — it is by far the common case.
    let preferred = folder.join(VIDEO_FILE);
    if preferred.is_file() {
        return Some(preferred);
    }
    VIDEO_EXTENSIONS
        .iter()
        .map(|ext| folder.join(format!("video.{ext}")))
        .find(|p| p.is_file())
}

/// A stream folder's name exactly as it appears on disk. Paths on the clip are
/// resolved relative to the take folder, so the case only has to survive to
/// keep the record honest — but a name the scanner saw beats one reconstructed
/// from a literal, especially with two spellings in play.
fn on_disk_name(folder: &Path) -> String {
    folder
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A stream folder's frame resolution, whichever shape it was captured in —
/// mirrors `stream_frame_count`'s own AVI-vs-BMP branch. `(0, 0)` means
/// unknown (e.g. an OBS MP4/MKV take, whose container walk isn't worth doing
/// just for this — see `stream_frame_count`'s own reasoning); callers treat
/// that as "fall back to a conservative estimate" rather than a hard error.
fn stream_dimensions(folder: &Path) -> (u32, u32) {
    if let Some(video) = stream_video_path(folder) {
        if is_finished_picture(&video) {
            return mov_probe::video_track(&video).map_or((0, 0), |track| track.size);
        }
        return avi_dimensions(&video).unwrap_or((0, 0));
    }
    read_bmp_dimensions(folder).unwrap_or((0, 0))
}

/// Frames in a stream folder, whichever shape it was captured in. The
/// renderer counts a take with no sound's picture again with it when the
/// render starts (#2300).
pub(crate) fn stream_frame_count(folder: &Path) -> usize {
    if let Some(video) = stream_video_path(folder) {
        if is_finished_picture(&video) {
            return mov_video_frames(&video).unwrap_or(0);
        }
        // Only AVI carries the count somewhere this cheap to reach. An
        // OBS-written MP4 or MKV keeps it behind a container walk that is not
        // worth doing for a progress bar, so 0 stands — which the UI shows as
        // an indeterminate bar rather than as a wrong number.
        return avi_frame_count(&video).unwrap_or(0);
    }
    count_bmps(folder)
}

/// Whether `video` is a finished picture HLAE's FFmpeg wrote (#1863): a
/// [`FINISHED_VIDEO_FILE`] in one of HLAE's numbered takes whose recorded
/// settings name such a Capture Codec. OBS takes can hold a file of that name
/// too, with a wav the user put beside it, so the settings decide where there
/// are any. A take with none is one by HLAE's wav beside its stream folder.
fn is_finished_picture(video: &Path) -> bool {
    let is_named_so = video
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(FINISHED_VIDEO_FILE));
    let Some(take_folder) = video.parent().and_then(Path::parent) else {
        return false;
    };
    is_named_so
        && is_hlae_take_folder(take_folder)
        && crate::hlcr::take_meta::read_for_take(take_folder)
            .and_then(|meta| meta.settings)
            .map_or_else(
                || take_wav(take_folder).is_some(),
                |settings| settings.recorded_finished(),
            )
}

/// [`is_finished_picture`] of the video in `stream`.
fn holds_finished_picture(stream: &Path) -> bool {
    stream_video_path(stream).is_some_and(|video| is_finished_picture(&video))
}

/// The video inside a stream folder, when that is what it holds.
fn stream_video(folder: &Path) -> Option<String> {
    stream_video_path(folder).and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// Whether Render Studio's scanner would admit this folder as a renderable take.
///
/// Shared with the capture-side take verification so "the capture succeeded"
/// and "Render Studio can actually see it" can never silently disagree — if
/// this predicate changes, both sides change together.
///
/// HLAE's `mirv_movie` plugin auto-numbers each recording into a `take0000`,
/// `take0001`, ... subfolder under whatever directory `mirv_movie_filename`
/// points at, to avoid overwriting a previous take written to the same path —
/// so the wav/bmp sequence actually lands one level deeper than the folder we
/// asked it to write to. `scan_folder_background` below dodges this for free
/// because `WalkDir` recurses into every subdirectory on its own; this check
/// has to look explicitly since it only tests one specific folder.
pub fn is_renderable_take(take_folder: &Path) -> bool {
    if take_shape_is_renderable(take_folder) {
        return true;
    }
    if let Ok(read_dir) = std::fs::read_dir(take_folder) {
        for entry in read_dir.flatten() {
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
                && entry
                    .file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .starts_with("take")
                && take_shape_is_renderable(&entry.path())
            {
                return true;
            }
        }
    }
    false
}

/// Whether this exact folder is what the scan hands out as a clip's
/// `take_folder`: it holds the streams itself, not through a nested `take*`.
/// Delete Take (#644) asks this, so it can never act on a block or session
/// folder that merely contains a take.
pub fn is_take_folder(folder: &Path) -> bool {
    take_shape_is_renderable(folder)
}

/// Frames the longest stream directly inside `folder` holds (one take
/// folder, not a block folder with HLAE's `take*` inside): an AVI's from its
/// header, a frame sequence's by its files. `None` when no stream there can
/// be counted this cheaply (an OBS MP4/MKV, an AGR take, no stream at all),
/// so an unknown length is never taken for a short one (#1105). An AVI whose
/// header says 0 frames was never finalised and counts as 0, and so does a
/// finished picture (#1863) whose index is missing.
pub fn take_frame_count(folder: &Path) -> Option<usize> {
    collect_image_folders(folder)
        .iter()
        .filter_map(|stream| match stream_video_path(stream) {
            Some(video)
                if video
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("avi")) =>
            {
                Some(avi_frame_count(&video).unwrap_or(0))
            }
            Some(video) if is_finished_picture(&video) => {
                Some(mov_video_frames(&video).unwrap_or(0))
            }
            Some(_) => None,
            None => Some(count_bmps(stream)),
        })
        .max()
}

/// The audio HLAE wrote beside the streams in one take folder (#1105): the
/// first `.wav` by name, as the render pass picks it.
pub fn take_wav(folder: &Path) -> Option<PathBuf> {
    collect_wav_files(folder)
        .first()
        .map(|name| folder.join(name))
}

/// Whether nothing under `block_folder` is a picture: no video file in any
/// container [`stream_video_path`] knows and no `.bmp` frame, at any depth
/// (#2082). HLAE writes a direct-to-video take's `sound.wav` itself, so a
/// take whose FFmpeg never started (HLAE's `ffmpeg.ini` names a path that
/// isn't there) still holds that sound and passes the loose "captured"
/// check. Looks everywhere rather than only where Render Studio does, so a
/// picture in a layout the scanner doesn't know still counts as one. `false`
/// for a folder that can't be read or holds nothing: that take is missing,
/// not one without a picture.
pub fn holds_no_picture(block_folder: &Path) -> bool {
    let is_picture = |path: &Path| {
        path.extension().is_some_and(|ext| {
            let ext = ext.to_string_lossy().to_lowercase();
            ext == "bmp" || VIDEO_EXTENSIONS.contains(&ext.as_str())
        })
    };
    use crate::sys::folder_walk::{Kind, Step, Walker};
    let mut files = 0usize;
    let mut found = false;
    Walker::new().max_depth(4).walk(block_folder, &mut |entry| {
        if entry.kind != Kind::File {
            return Step::Enter;
        }
        files += 1;
        if is_picture(&entry.path) {
            found = true;
            return Step::Stop;
        }
        Step::Enter
    });
    files > 0 && !found
}

/// The three admissible shapes, checked against one specific folder.
///
/// 1. **Audio beside a stream folder.** How HLAE writes a take, whether that
///    stream folder holds a BMP sequence or a `mirv_movie_ffmpeg` video: the
///    audio is a separate `sound.wav` that the render pass muxes in.
/// 2. **A stream folder holding a video that already contains its audio.** How
///    an OBS take arrives, because OBS records A/V together and there is no
///    wav to find.
/// 3. **An HLAE take with its sound turned off** (#2300): one of HLAE's
///    numbered `take*` folders holding a stream HLAE wrote, and no wav,
///    because `mirv_movie_export_sound` was 0. It renders with a silent
///    track ([`ClipData::has_no_sound`]).
///
/// The second case tests for the audio *stream*, not merely for a video file.
/// A muted OBS source produces a video that is valid in every respect and
/// silent, and admitting it would mean the render pass emits a clip with no
/// sound and no error — exactly the plausible-looking-but-wrong output this
/// pipeline keeps being bitten by. The check is cheap because the answer is in
/// the container header. The third case is told from it by the capture mode
/// the take's `dodstudio_take.json` records ([`recorded_as_obs`]), and, for a
/// take with none recorded, by what is on disk rather than where: OBS takes
/// sit under `take0000/all/` too, but OBS writes MP4, MKV or MOV unless its
/// Custom Output (FFmpeg) is set to another container, and never a frame
/// sequence ([`is_hlae_stream`]).
fn take_shape_is_renderable(folder: &Path) -> bool {
    shape_is_renderable(
        folder,
        &collect_image_folders(folder),
        &collect_wav_files(folder),
    )
}

/// `take_shape_is_renderable` for a folder whose streams and wavs the caller
/// already listed, so the folder isn't read again.
fn shape_is_renderable(folder: &Path, streams: &[PathBuf], wav_files: &[String]) -> bool {
    if streams.is_empty() {
        return false;
    }
    if !wav_files.is_empty() {
        return true;
    }
    streams
        .iter()
        .any(|s| sound_without_wav(folder, s).is_some())
}

/// Where a stream's sound comes from in a take with no wav.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SoundWithoutWav {
    /// The video carries it: an OBS take.
    InVideo,
    /// There is none: an HLAE take recorded with its sound off (#2300).
    NoSound,
}

/// The sound of `stream` in `take_folder`, a take with no wav: in its video,
/// none at all (an HLAE take), or `None` when the stream is not admitted.
/// A silent video that HLAE didn't write (a muted OBS source), and a stream
/// in a folder that isn't one of HLAE's numbered takes (a stray folder of
/// pictures), are not admitted.
fn sound_without_wav(take_folder: &Path, stream: &Path) -> Option<SoundWithoutWav> {
    if stream_video_path(stream).is_some_and(|v| video_has_audio(&v)) {
        return Some(SoundWithoutWav::InVideo);
    }
    let hlae_wrote_it =
        is_hlae_take_folder(take_folder) && is_hlae_stream(stream) && !recorded_as_obs(take_folder);
    hlae_wrote_it.then_some(SoundWithoutWav::NoSound)
}

/// Whether the take's `dodstudio_take.json` says OBS recorded it (its
/// settings' `mode`, #1085). OBS's Custom Output (FFmpeg) can write an AVI,
/// so a muted OBS take can look like an HLAE one on disk; what Studio
/// recorded tells them apart. `false` for a take with no settings recorded
/// (captured before them, or assembled by hand), which the file rules decide.
fn recorded_as_obs(take_folder: &Path) -> bool {
    crate::hlcr::take_meta::read_for_take(take_folder)
        .and_then(|meta| meta.settings)
        .is_some_and(|settings| settings.mode == crate::patch::CaptureMode::Obs.to_str_id())
}

/// Whether `folder` is one of the numbered folders HLAE's `mirv_movie`
/// writes each recording into (`take0000`, `take0001`, ...): `take` and
/// digits, any case. Every HLAE take sits in one, so a folder of pictures
/// elsewhere is never taken for a take with its sound off (#2300).
fn is_hlae_take_folder(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| {
        let name = name.to_string_lossy().to_lowercase();
        name.strip_prefix("take")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Whether HLAE wrote this stream folder: a frame sequence (its
/// `00000.bmp`), or `mirv_movie_ffmpeg`'s [`VIDEO_FILE`] (#2300) or
/// [`FINISHED_VIDEO_FILE`] ([`is_finished_picture`], #1863). OBS writes
/// MP4, MKV or MOV, but its Custom Output (FFmpeg) can write an AVI too, so
/// [`sound_without_wav`] also asks what the take recorded.
fn is_hlae_stream(stream: &Path) -> bool {
    stream.join("00000.bmp").exists()
        || stream_video_path(stream).is_some_and(|v| {
            v.extension().is_some_and(|e| e.eq_ignore_ascii_case("avi")) || is_finished_picture(&v)
        })
}

/// A BMP stream folder: its first frame is there. Never a take itself, and
/// the scan doesn't descend into it: listing its thousands of frames as
/// candidate takes was two of the three times each one was read.
fn is_bmp_stream_folder(entry: &walkdir::DirEntry) -> bool {
    entry.file_type().is_dir() && entry.path().join("00000.bmp").exists()
}

pub fn scan_folder_background(
    source_folders: Vec<PathBuf>,
    tx: mpsc::Sender<ClipData>,
    status_tx: mpsc::Sender<String>,
) -> usize {
    let mut count = 0;
    let mut processed_folders = HashSet::new();
    let mut accumulated_clips = Vec::new();

    for source_folder in source_folders {
        if !source_folder.exists() || !source_folder.is_dir() {
            continue;
        }

        // walkdir does not follow links by default; the depth cap is #376's.
        // An output folder can be a drive root, whose Recycle Bin keeps
        // deleted takes under their own names (#843).
        for entry in WalkDir::new(&source_folder)
            .max_depth(crate::sys::folder_walk::Walker::DEFAULT_MAX_DEPTH)
            .into_iter()
            .filter_entry(|e| {
                !is_bmp_stream_folder(e)
                    && !(e.depth() > 0
                        && e.file_type().is_dir()
                        && (crate::sys::folder_walk::is_system_folder(e.file_name())
                            // A Test Capture's 1 s take is a look check,
                            // not a clip to render (#2113).
                            || crate::hlcr::test_capture::is_test_capture_folder(
                                e.file_name(),
                            )))
            })
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_dir() {
                continue;
            }

            let take_folder = entry.path().to_path_buf();
            if processed_folders.contains(&take_folder) {
                continue;
            }

            let mut image_folders = collect_image_folders(&take_folder);
            if image_folders.is_empty() {
                continue;
            }
            let wav_files = collect_wav_files(&take_folder);
            // Shared with the capture-side take-verification predicate so the
            // two can never silently disagree about what counts as a take —
            // admits both the wav-beside-a-stream shape and an OBS take
            // (a stream folder whose video already carries its own audio).
            if !shape_is_renderable(&take_folder, &image_folders, &wav_files) {
                continue;
            }

            // Valid take found!
            processed_folders.insert(take_folder.clone());
            let _ = status_tx.send(format!(
                "Found take: {}",
                take_folder
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ));

            // Prioritize sound.wav if it exists. `None` means an OBS take —
            // its audio is already muxed into the video, so there is no wav
            // to pick among — or an HLAE take with no sound (#2300).
            let sound_wav_exists = wav_files.iter().any(|f| f.to_lowercase() == "sound.wav");
            let wav_to_use = if sound_wav_exists {
                Some("sound.wav".to_string())
            } else {
                wav_files.first().cloned()
            };
            // An OBS take Studio saw start late or fail to stop (#2110).
            let partial = crate::obs::take_state::partial_take(&take_folder);

            let take_name = take_folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let demo_name = take_folder
                .parent()
                .and_then(|p| p.file_name())
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();

            // Without a wav, the name says where the sound comes from: an
            // OBS take's video, or none at all (#2300).
            let base_name_for = |sound: Option<SoundWithoutWav>| match &wav_to_use {
                Some(wav) => {
                    let wav_stem = Path::new(wav)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    if wav_stem.to_lowercase() == "sound" {
                        format!("{}-{}-{}", demo_name, take_name, wav_stem)
                    } else {
                        wav_stem
                    }
                }
                None if sound == Some(SoundWithoutWav::NoSound) => {
                    format!("{}-{}-silent", demo_name, take_name)
                }
                None => format!("{}-{}-obs", demo_name, take_name),
            };

            // Keyed lowercase. The BMP path produces `all`/`hudcolor`/`hudalpha`,
            // but HLAE names those same streams `hudColor`/`hudAlpha` in the
            // `mirv_movie_ffmpeg` command, and nothing here has proven which
            // spelling FFmpeg mode uses for the folder. An exact-case lookup
            // that guessed wrong would not error — it would quietly skip the
            // HUD bundling and emit two unrelated clips instead of one merged
            // render, which is the kind of wrong output this pipeline is bad at
            // noticing. Windows resolves the paths case-insensitively either
            // way, so only this lookup was ever at risk.
            //
            // `docs/archive/render_studio_hlcr_parity.md` notes the standalone HLCR
            // pairs folders generically instead — any `alpha`/`mask` folder with
            // a same-frame-count `color`/`rgb` one — which is more robust than
            // literal names and remains the better long-term shape.
            let folder_names: HashMap<String, PathBuf> = image_folders
                .iter()
                .map(|p| {
                    let name = p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase();
                    (name, p.clone())
                })
                .collect();

            // Bundle HLAE split streams if "all", "hudcolor", and "hudalpha" exist
            if folder_names.contains_key("all")
                && folder_names.contains_key("hudcolor")
                && folder_names.contains_key("hudalpha")
            {
                #[expect(
                    clippy::unwrap_used,
                    reason = "contains_key was checked for all three names just above"
                )]
                let all_folder = folder_names.get("all").unwrap();
                #[expect(
                    clippy::unwrap_used,
                    reason = "contains_key was checked for all three names just above"
                )]
                let hud_color_folder = folder_names.get("hudcolor").unwrap();
                #[expect(
                    clippy::unwrap_used,
                    reason = "contains_key was checked for all three names just above"
                )]
                let hud_alpha_folder = folder_names.get("hudalpha").unwrap();
                let frame_count = stream_frame_count(all_folder);
                let (width, height) = stream_dimensions(all_folder);
                let date = get_clip_date(all_folder);

                // `take_shape_is_renderable` above only asked whether *some*
                // stream in this take has audio, which is enough to admit the
                // take but not enough to admit `all` specifically — the same
                // reasoning the "process remaining folders" loop below applies
                // per stream. And a HUD/alpha composite needs a real wav, or
                // no sound at all: the alpha stream is a mask, never a mix,
                // so an OBS take's sound in its `all` video can't cover it,
                // and `run_render_job` rejects such a `hud_only` outright.
                // An HLAE take with its sound off renders both with a silent
                // track (#2300), when HLAE wrote all three streams.
                let all_sound = match wav_to_use {
                    Some(_) => None,
                    None => sound_without_wav(&take_folder, all_folder),
                };
                let all_has_no_sound = all_sound == Some(SoundWithoutWav::NoSound);
                let hud_has_no_sound = all_has_no_sound
                    && is_hlae_stream(hud_color_folder)
                    && is_hlae_stream(hud_alpha_folder);

                if wav_to_use.is_some() || all_sound.is_some() {
                    let base_name = base_name_for(all_sound);
                    let clip_all = ClipData {
                        clip_name: None,
                        take_folder: take_folder.to_string_lossy().into_owned(),
                        clip_type: ClipType::Single,
                        img_folder: on_disk_name(all_folder),
                        wav_file: wav_to_use.clone(),
                        base_name: base_name.clone(),
                        frame_count,
                        width,
                        height,
                        date: date.clone(),
                        video_file: stream_video(all_folder),
                        alpha_folder: None,
                        partial,
                        has_no_sound: all_has_no_sound,
                        finished_picture: holds_finished_picture(all_folder),
                    };
                    accumulated_clips.push(clip_all);

                    if wav_to_use.is_some() || hud_has_no_sound {
                        let clip_hud = ClipData {
                            clip_name: None,
                            take_folder: take_folder.to_string_lossy().into_owned(),
                            clip_type: ClipType::HudOnly,
                            // Both halves of the pair are named from what is actually on
                            // disk, so the renderer never has to reconstruct either one
                            // from a literal. The lookup keys above are lowercased for
                            // matching only — HLAE writes `hudColor`/`hudAlpha` in the
                            // `mirv_movie_ffmpeg` command, and these carry whichever
                            // spelling the capture produced.
                            img_folder: on_disk_name(hud_color_folder),
                            wav_file: wav_to_use.clone(),
                            base_name: base_name.clone(),
                            frame_count,
                            width,
                            height,
                            date: date.clone(),
                            video_file: stream_video(hud_color_folder),
                            alpha_folder: Some(on_disk_name(hud_alpha_folder)),
                            partial,
                            has_no_sound: hud_has_no_sound,
                            // The render merges the matte in, so it always encodes.
                            finished_picture: false,
                        };
                        accumulated_clips.push(clip_hud);
                    }
                }

                // Remove bundled folders from list to avoid double-processing
                image_folders.retain(|p| {
                    let name = p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase();
                    name != "all" && name != "hudcolor" && name != "hudalpha"
                });
            }

            // Process remaining folders
            for img_folder in image_folders {
                // `take_shape_is_renderable` above only asked whether *some*
                // stream in this take is admitted — enough to admit the take,
                // not enough to admit every stream in it. With no take-level
                // wav, a silent video HLAE didn't write must still be skipped
                // individually, or it would render with no audio and no
                // error: exactly what `video_has_audio` exists to prevent for
                // a lone OBS take.
                let sound = match wav_to_use {
                    Some(_) => None,
                    None => match sound_without_wav(&take_folder, &img_folder) {
                        Some(sound) => Some(sound),
                        None => continue,
                    },
                };
                let frame_count = stream_frame_count(&img_folder);
                let (width, height) = stream_dimensions(&img_folder);
                let folder_name = img_folder
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let date = get_clip_date(&img_folder);
                let clip = ClipData {
                    clip_name: None,
                    take_folder: take_folder.to_string_lossy().into_owned(),
                    clip_type: ClipType::Single,
                    img_folder: folder_name,
                    wav_file: wav_to_use.clone(),
                    base_name: base_name_for(sound),
                    frame_count,
                    width,
                    height,
                    date,
                    video_file: stream_video(&img_folder),
                    alpha_folder: None,
                    partial,
                    has_no_sound: sound == Some(SoundWithoutWav::NoSound),
                    finished_picture: holds_finished_picture(&img_folder),
                };
                accumulated_clips.push(clip);
            }
        }
    }

    // Deterministic sorting
    accumulated_clips.sort_by(|a, b| {
        a.take_folder
            .cmp(&b.take_folder)
            .then_with(|| a.img_folder.cmp(&b.img_folder))
            .then_with(|| a.clip_type.cmp(&b.clip_type))
    });

    for clip in accumulated_clips {
        let _ = tx.send(clip);
        count += 1;
    }

    count
}

fn count_bmps(folder: &Path) -> usize {
    let mut count = 0;
    if let Ok(read_dir) = std::fs::read_dir(folder) {
        for entry in read_dir.flatten() {
            if let Ok(file_type) = entry.file_type()
                && file_type.is_file()
            {
                let path = entry.path();
                if let Some(ext) = path.extension()
                    && ext.to_string_lossy().to_lowercase() == "bmp"
                {
                    count += 1;
                }
            }
        }
    }
    count
}

fn get_clip_date(img_folder_path: &Path) -> String {
    let bmp_path = img_folder_path.join("00000.bmp");
    if let Ok(metadata) =
        std::fs::metadata(&bmp_path).or_else(|_| std::fs::metadata(img_folder_path))
        && let Ok(created) = metadata.created().or_else(|_| metadata.modified())
    {
        return chrono::DateTime::<chrono::Local>::from(created)
            .format("%Y-%m-%d %I:%M %p")
            .to_string();
    }
    "-".to_string()
}

#[cfg(test)]
#[path = "scanner_tests.rs"]
mod tests;
