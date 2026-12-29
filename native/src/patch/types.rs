// patch/types.rs
// Pure data layer: structs, enums, and their direct impl blocks.
// No file I/O, no thread spawning.

use crate::shared::paths::default_goldsrc_hooks_dll_path;
use std::sync::{Arc, atomic::AtomicBool};

pub const MAX_PAYLOAD_LIMIT_BYTES: usize = 2_097_152;
pub const MAX_PAYLOAD_SIZE: usize = MAX_PAYLOAD_LIMIT_BYTES;

// ── Direct-to-video capture codec ─────────────────────────────────────────────

/// What `mirv_movie_ffmpeg` encodes to when direct-to-video capture is on.
///
/// **Lossless and RGB/4:4:4, but for [`Self::HevcNvenc`].** Two reasons, both
/// load-bearing:
///
/// - A take in one of the lossless codecs is an intermediate that the render
///   re-encodes, so a lossy one there would bake in artefacts for no benefit.
///   `HevcNvenc` is the finished picture itself: the render only adds the
///   sound and never re-encodes it (#1863).
/// - `hudAlpha` carries the HUD matte in its **red channel** and the renderer
///   reads it with `extractplanes=r`. Any chroma-subsampled codec would destroy
///   that silently — garbage HUD edges, no error anywhere. So `HevcNvenc`
///   is only ever given to HLAE's composited picture
///   (`builder::helper_cfg`); a layer stays Ut Video.
///
/// Sizes measured 2026-12-03 on 600 frames of a real 1280x720 BMP capture
/// (1,582 MB raw) with FFmpeg 9.1 and each entry's exact `args` (#1662).
/// **These are transcode figures with every core free, not capture-time.**
/// HLAE pipes frames live, so an encoder that cannot keep up slows the capture
/// instead of failing, and the size ranking is probably close to the inverse
/// of the real-time-viability ranking.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq, Default)]
pub enum CaptureCodec {
    /// Built for real-time capture: fast, multithreaded, simple prediction.
    /// 806 MB (0.51x), ~950 fps. The default, and the only one proven in a
    /// real capture.
    #[default]
    UtVideo,
    /// Smaller (705 MB, 0.45x) but a range coder with context modelling —
    /// heavier per frame, and competing with `hl.exe` for cores during capture.
    Ffv1,
    /// About the size of FFV1 (681 MB, 0.43x here; larger than FFV1 on noisy
    /// frames), and the slowest to encode (~65 fps).
    X264Lossless,
    /// No compression — the same size as the BMP sequence, and ~829 MB/s of
    /// disk write at 300fps/720p, past a SATA SSD's ceiling. Kept as the
    /// zero-CPU option for a machine that is CPU-bound rather than disk-bound.
    RawVideo,
    /// The finished clip's picture, encoded by an NVIDIA card while the game
    /// records (#1863, `docs/nvenc_direct_capture.md`): lossy, 4:2:0.
    HevcNvenc,
}

impl CaptureCodec {
    /// The `-c:v ...` fragment placed at the head of the `mirv_movie_ffmpeg`
    /// options string.
    ///
    /// The pixel format is explicit on every entry rather than left to FFmpeg's
    /// negotiation: an automatic choice that happens to be RGB today is what
    /// silently destroys the HUD alpha the day it stops being true. Each one is
    /// an 8-bit RGB format that encoder accepts, because FFmpeg replaces a
    /// format the encoder refuses with its own pick and only warns (#1662:
    /// `gbrp` with FFV1 became `bgr0`, and with `libx264` became `yuv444p`,
    /// which is not lossless). HLAE pipes `bgr24` or `bgra`; every entry was
    /// checked bit-exact against both, on FFmpeg 7.1, 8.1 and 9.1.
    ///
    /// x264 is `libx264rgb`: plain `libx264` only takes YUV, so it can never be
    /// lossless from RGB input.
    pub fn args(self) -> &'static str {
        match self {
            Self::UtVideo => "-c:v utvideo -pix_fmt gbrp",
            Self::Ffv1 => "-c:v ffv1 -level 3 -pix_fmt bgr0",
            Self::X264Lossless => "-c:v libx264rgb -qp 0 -pix_fmt bgr24",
            Self::RawVideo => "-c:v rawvideo -pix_fmt bgr24",
            // A constant QP, as the NVENC renders use: no bitrate ceiling
            // (#1853). `hvc1` is the tag players and editors read HEVC by. The
            // flags make FFmpeg's conversion to YUV exact (`accurate_rnd` does
            // the work): its fast one leaves red and blue 1.5 of 255 too low, a
            // green tint the recording, with no original behind it, would keep.
            Self::HevcNvenc => {
                "-c:v hevc_nvenc -preset p4 -tune hq -rc constqp -qp 15 -sws_flags accurate_rnd+full_chroma_int -pix_fmt yuv420p -tag:v hvc1"
            }
        }
    }

    /// Round-trips with `from_str_id` so a persisted setting parses back
    /// without a second, drifting mapping — same contract as `RenderCodec`.
    pub fn to_str_id(self) -> &'static str {
        match self {
            Self::UtVideo => "utvideo",
            Self::Ffv1 => "ffv1",
            Self::X264Lossless => "x264_lossless",
            Self::RawVideo => "rawvideo",
            Self::HevcNvenc => "hevc_nvenc",
        }
    }

    /// Unrecognised ids fall back to the default rather than failing: a settings
    /// file naming a codec this build does not have should not stop a capture.
    pub fn from_str_id(id: &str) -> Self {
        match id {
            "ffv1" => Self::Ffv1,
            "x264_lossless" => Self::X264Lossless,
            "rawvideo" => Self::RawVideo,
            "hevc_nvenc" => Self::HevcNvenc,
            _ => Self::UtVideo,
        }
    }

    /// Whether the recording is the finished clip's picture, which the render
    /// only adds the sound to, rather than a lossless intermediate.
    pub fn records_finished_picture(self) -> bool {
        self == Self::HevcNvenc
    }
}

// ── Command scheduling ────────────────────────────────────────────────────────

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct CustomCommand {
    pub command: String,
    pub offset: f32,
    pub relation: CommandRelation,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum CommandRelation {
    Before,
    After,
}

// ── High-level patch options (used by the dem-crate API path) ─────────────────

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PatchOptions {
    pub exit_on_finish: bool,
    pub init_commands: Vec<String>,
    pub custom_commands: Vec<CustomCommand>,
    pub fast_forward_speed: Option<f32>,
    pub hltv_spec_player: Option<String>,
    pub initial_delay: Option<f32>,
    pub pre_record_buffer: Option<f32>,
    pub record_start_lead: Option<f32>,
    pub record_stop_trail: Option<f32>,
    pub post_record_buffer: Option<f32>,
    pub player_deaths: Option<Vec<f32>>,
}

// ── Capture result types ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum HighlightStatus {
    #[default]
    None,
    Pending,
    Captured,
    Rendered,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CaptureStreak {
    pub start_tick: i32,
    pub end_tick: i32,
    pub source_demo: String,
    pub target_player: Option<String>,
    pub kill_count: usize,
    pub timeline_string: String,
    pub duration_string: String,
    pub player_index: usize,
    /// Raw kill events: (tick, abs_time_secs, weapon). Stored so update_visuals
    /// can rebuild timeline_string from any sub-slice without needing frame_times.
    pub kills: Vec<(i32, f32, String)>,
    pub start_index: usize,
    pub end_index: usize,
    pub total_demo_frames: i32,
    pub demo_fps: f32,
    #[serde(default)]
    pub viewdemo_times: Vec<f32>,
    #[serde(skip, default)]
    pub frame_times: Arc<Vec<f32>>,
    #[serde(default)]
    pub status: HighlightStatus,
    #[serde(default)]
    pub match_start_tick: Option<i32>,
    /// `source_demo`'s size and start hash when it was scanned
    /// (`demo_hasher::demo_key_text`). Every tick above counts frames of that
    /// file, so a different file saved under the same name since must stop a
    /// batch before anything is patched (#196). `None` for streaks from
    /// before this field existed, which are not checked.
    #[serde(default)]
    pub source_key: Option<String>,
    /// An HLTV demo's highlight: the camera follows no one by itself, so a
    /// capture puts it on this player (`ds_spec_target`, #247). False
    /// for a POV demo, whose footage is its recorder's.
    #[serde(default)]
    pub spectated: bool,
    /// The player's SteamID64, when the demo carries one, so the UI can
    /// name them beyond this demo (#573).
    #[serde(default)]
    pub steam_id: Option<String>,
    /// The player recorded this POV demo (`analysis::highlights::Highlight::
    /// recorder`). Which rows exist is decided before this is set (D18, #573);
    /// this only lets the UI badge the recorder's rows.
    #[serde(default)]
    pub recorded_this_demo: bool,
    /// Whether each of `kills` was a headshot (#1128), as Studio's scan told
    /// the frontend, for the kill times a render carries
    /// (`hlcr::kill_times`). Empty when the scan is older than them, and in
    /// a streak straight from the scanner (`clip_facts` holds them there).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headshots: Vec<analysis::Headshot>,
}

impl CaptureStreak {
    /// Rebuilds `timeline_string`, `duration_string`, `kill_count`, `start_tick`,
    /// and `end_tick` from `kills[start_index..=end_index]`. Must be called after
    /// any mutation of `start_index` or `end_index`. Studio's
    /// `updateStreakVisuals` (`studio/src/streak_visuals.js`) does the same:
    /// both are tested on `test-fixtures/streak_visuals.json` (#2173).
    pub fn update_visuals(&mut self) {
        if self.kills.is_empty() {
            return;
        }
        let end = self.end_index.min(self.kills.len().saturating_sub(1));
        let start = self.start_index.min(end);
        let slice = &self.kills[start..=end];

        self.start_tick = slice[0].0;
        self.end_tick = slice[slice.len() - 1].0;
        self.kill_count = slice.len();

        #[expect(clippy::unwrap_used, reason = "the slice has at least one kill")]
        let total_secs = (slice.last().unwrap().1 - slice[0].1).max(0.0).round() as i32;
        self.duration_string = format!("{}:{:02}", total_secs / 60, total_secs % 60);

        let mut parts: Vec<String> = Vec::with_capacity(slice.len());
        for (i, (_, abs_time, weapon)) in slice.iter().enumerate() {
            // A kill with no weapon name reads "Unknown", never a blank
            // between two commas (#2173), cleaned as the in-game tab does (#2203).
            let weapon_clean = analysis::weapon_label(weapon).to_string();
            if i == 0 {
                parts.push(weapon_clean);
            } else {
                let gap_sec = (abs_time - slice[i - 1].1).max(0.0).round() as i32;
                parts.push(format!(
                    "(+{}:{:02}) {}",
                    gap_sec / 60,
                    gap_sec % 60,
                    weapon_clean
                ));
            }
        }
        self.timeline_string = parts.join(", ");
    }
}

/// One recording block — the unit HLAE actually writes to disk as a take folder.
///
/// Distinct from a highlight: `build_batch_queue` merges highlights that overlap
/// (once pre/post-roll is applied) into a single continuous recording, so one
/// block can be the source of several highlight rows. `source_streak_indices`
/// carries that fan-out, indexing into the `raw_streaks` slice the caller passed
/// in — i.e. positions in the dispatched capture payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CaptureBlock {
    /// Chained demo name this block belongs to, e.g. `dodstudio_chain_01`.
    pub demo_name: String,
    /// Index into the job's merged blocks; matches the `_route_{N}` alias and
    /// the `_b{N}` suffix on the take folder.
    pub block_index: usize,
    pub drive_index: usize,
    /// Absolute path HLAE is expected to write this take to.
    pub take_folder: std::path::PathBuf,
    /// `session_id/chain_JJ_bN` — see `crate::shared::paths::take_key`.
    pub take_key: String,
    pub source_streak_indices: Vec<usize>,
    pub start_tick: i32,
    pub end_tick: i32,
    /// Frame ordinal `sys_record_start` fires on — the first frame that lands
    /// in the take. Distinct from `start_tick`, which is the highlight's own
    /// bound and carries neither the record lead nor the pre-roll. The decal
    /// flush keys off these two: everything outside them is scrubbed.
    #[serde(default)]
    pub record_start_tick: i32,
    /// Frame ordinal `sys_record_stop` fires on, after the record trail and
    /// any end-of-demo clamp.
    #[serde(default)]
    pub record_stop_tick: i32,
    /// How many gaps between kills this take records sped up (#831,
    /// `builder::kill_gaps`): its frames are fewer than its record window's.
    /// 0 for a take recorded at real time throughout, which is every take of
    /// a patched batch.
    #[serde(default)]
    pub ramped_gaps: usize,
    /// What this recording is planned to hold, in seconds on the `viewdemo` clock (#1084):
    /// written beside the take so its length and kills can be checked.
    /// `None` when the highlight's kills have no `viewdemo` times to plan from.
    #[serde(default)]
    pub plan: Option<crate::hlcr::take_plan::TakePlan>,
    /// What this recording is expected to need on its capture drive: the
    /// figure `build_batch_queue` routed it to the drive by. Render While
    /// Capturing checks each clip's room against this same figure, so a
    /// running batch never holds for room the plan didn't count on (#1497).
    /// Only the batch being built carries it: it is not saved with the take,
    /// so a block read back from disk has `None`, which is "not planned",
    /// never "needs nothing" (#1613).
    #[serde(skip)]
    pub planned_bytes: Option<u64>,
    /// The folder link beside `hl.exe` this block's take is written through
    /// when the batch routes each clip through its own (#1489,
    /// `builder::live_routes`). It starts at the planned drive; Studio points
    /// it at another capture drive only when the clip can never fit there or
    /// the batch holds for its room, and `take_folder` follows. `None` when
    /// the block writes through its drive's capture link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_link: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone)]
pub struct PatchJob {
    pub source_demo: String,
    pub output_demo: std::path::PathBuf,
    pub streaks: Vec<CaptureStreak>,
    pub target_player: Option<String>,
    pub init_commands: Vec<String>,
    pub scheduled_commands: Vec<(i32, String)>,
    /// (tick, label) pairs — each becomes a named `svc_director` STUFFTEXT event
    /// in the `viewdemo` Event List labelled `"<N> kills: <timeline_string>"`.
    pub director_events: Vec<(i32, String)>,
    pub block_routes: Vec<(i32, i32, usize)>,
    /// Where each block's frames will land, and which payload highlights it
    /// covers. Empty for the primer job and for preview-only jobs.
    pub blocks: Vec<CaptureBlock>,
}

/// One drive `build_batch_queue`'s AOT allocation touched, and the headroom
/// figure `capture_engine`'s pre-launch check must re-validate before
/// spawning `hl.exe`.
#[derive(Debug, Clone)]
pub struct DriveHeadroom {
    pub path: std::path::PathBuf,
    pub free_bytes: u64,
}

// ── Capture mode ──────────────────────────────────────────────────────────────

/// How a batch's frames get off the screen and onto disk.
///
/// One enum rather than a pair of booleans, because the three are mutually
/// exclusive and a `ffmpeg_capture && obs_capture` state has no meaning — the
/// type is the place to make that unrepresentable rather than a validation step
/// somebody can forget to call.
///
/// See `docs/direct_to_video_capture.md` (#42) and
/// `docs/obs_alternate_capture.md` (#65).
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum CaptureMode {
    /// HLAE writes a numbered BMP per frame. Deterministic, frame-exact, and by
    /// far the most disk-hungry — a 17-block batch at 120fps with separate HUD
    /// measured on the order of 300 GB.
    #[default]
    FrameSequence,
    /// HLAE pipes frames to an FFmpeg it spawns itself (`mirv_movie_ffmpeg`).
    /// Same determinism, one video file per stream instead of the sequence.
    DirectToVideo,
    /// OBS records the game window in real time and dod-studio only tells it
    /// when to start and stop. HLAE records nothing at all in this mode.
    ///
    /// Not deterministic and not capable of high frame rates — it captures
    /// whatever the screen actually showed. In exchange the file is finished
    /// and playable the moment the clip ends, audio already muxed.
    Obs,
    /// No video at all: HLAE's `mirv_agr` records every drawn model's bones
    /// and the camera into one `.agr` file per block, for the Blender page
    /// (#403, #450). `mirv_recordmovie` is never issued; the record aliases
    /// start and stop `mirv_agr` instead, and `host_framerate` pins the
    /// recorded rate to `PatcherConfig::agr_fps`.
    Agr,
}

impl CaptureMode {
    pub fn to_str_id(self) -> &'static str {
        match self {
            Self::FrameSequence => "frame_sequence",
            Self::DirectToVideo => "direct_to_video",
            Self::Obs => "obs",
            Self::Agr => "agr",
        }
    }

    /// Unknown ids fall back to the safe default rather than erroring: a
    /// settings file from a newer build naming a mode this one does not have
    /// should degrade to the path that always works, not refuse to load.
    pub fn from_str_id(id: &str) -> Self {
        match id {
            "direct_to_video" => Self::DirectToVideo,
            "obs" => Self::Obs,
            "agr" => Self::Agr,
            _ => Self::FrameSequence,
        }
    }

    /// Whether HLAE records a movie (`mirv_recordmovie_*`). False for OBS,
    /// where the engine simply plays back, and for AGR, where HLAE records
    /// with `mirv_agr` instead and writes no frames.
    pub fn hlae_records(self) -> bool {
        matches!(self, Self::FrameSequence | Self::DirectToVideo)
    }
}

/// What a capture does with a long gap between two kills inside one clip
/// (#831): Configuration's "Gaps between kills over N s".
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KillGapMode {
    /// Recorded at real time, like the rest of the clip.
    #[default]
    Keep,
    /// Recorded at `KillGaps::speed` (`dem_speed`), so the clip plays the
    /// gap sped up. Seek Between Clips only: a patched demo has no demo
    /// player clock to speed up (`builder::kill_gaps`).
    FastForward,
}

/// Configuration's "Gaps between kills over [N] s: Keep / Fast-forward [4]x"
/// (#831). Off (`Keep`) unless the user picks Fast-forward.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub struct KillGaps {
    pub mode: KillGapMode,
    /// A gap counts when two kills are more than this far apart.
    pub over_seconds: f32,
    /// How many times real time a fast-forwarded gap plays at.
    pub speed: f32,
}

/// Review's own "Fast-forward gaps over 8 s" default (#665,
/// `review_settings.js`), so the two settings start from the same idea of a
/// long gap.
pub const DEFAULT_KILL_GAP_SECONDS: f32 = 8.0;
/// Review's default fast-forward speed (`review.rs`), the speed #831's
/// capture probe measured.
pub const DEFAULT_KILL_GAP_SPEED: f32 = 4.0;
/// The fastest a gap may play: the top speed of the demo player's playback
/// bar, which it never passes, whatever `dem_speed` asks. Measured with HLAE:
/// gaps set to 8x recorded at the length 4x gives (#2383). A faster speed (a settings
/// file from when 16x was allowed) counts as this one.
pub const MAX_KILL_GAP_SPEED: f32 = 4.0;

impl Default for KillGaps {
    fn default() -> Self {
        Self {
            mode: KillGapMode::Keep,
            over_seconds: DEFAULT_KILL_GAP_SECONDS,
            speed: DEFAULT_KILL_GAP_SPEED,
        }
    }
}

impl KillGaps {
    /// The speed gaps are recorded at, or `None` when gaps are kept: mode
    /// Keep, or a gap length or speed that can't fast-forward anything
    /// (not a positive number, or a speed of 1x or less). Clamped to
    /// [`MAX_KILL_GAP_SPEED`].
    pub fn ramp_speed(&self) -> Option<f32> {
        let usable = self.mode == KillGapMode::FastForward
            && self.over_seconds.is_finite()
            && self.over_seconds > 0.0
            && self.speed.is_finite()
            && self.speed > 1.0;
        usable.then(|| self.speed.min(MAX_KILL_GAP_SPEED))
    }
}

/// Minimum gap between one take's stop and the next one's start, for OBS.
///
/// `builder::MIN_TAKE_SEPARATION_SECONDS` is HLAE's, 0.5 s from HLAE's
/// measured ~0.28 s finalise (#9). OBS took **~1.065 s** to finalise a file
/// after `StopRecord` returned, measured repeatedly, so HLAE's guard is far
/// too tight for this path.
///
/// 2.0 s rather than 1.1 s because the measurement is one machine writing one
/// container, the cost of being wrong is a lost take, and the cost of being
/// generous is a second of connective footage inside a merged clip.
///
/// Lives here rather than beside the client so the patcher can read it without
/// depending on the `obs` module.
pub const OBS_TAKE_SEPARATION_SECONDS: f32 = 2.0;

/// The rate AGR mode records at when `PatcherConfig::agr_fps` is 0 or absent.
/// AGR's own rate rather than Capture FPS: an AGR take is rebuilt in Blender,
/// and a high recorded rate makes those renders far slower, so following a
/// 300 fps Capture FPS was the wrong default for it. Studio's
/// `DEFAULT_AGR_FPS` in `studio/src/agr_rate.js` mirrors it (a test checks).
pub const DEFAULT_AGR_FPS: i32 = 30;

/// Where OBS is and how to talk to it.
///
/// Only read when `capture_mode` is `Obs`. The password is the user's own
/// obs-websocket secret; it is stored with the rest of the settings and never
/// logged — see `ObsConfig::redacted` for the form that goes into log lines.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ObsConfig {
    pub host: String,
    pub port: u16,
    /// Empty when OBS has authentication switched off.
    pub password: String,
    /// How DoD Studio's OBS profile encodes (`obs::encoder`).
    #[serde(default)]
    pub recording_quality: ObsRecordingQuality,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 4455,
            password: String::new(),
            recording_quality: ObsRecordingQuality::default(),
        }
    }
}

/// The recording quality a user picks for OBS mode (#1060). Every NVENC
/// choice is single-pass with no lookahead and no B-frames, which is what
/// holds 120 fps at 1440p on an RTX 3070 Ti; they differ in codec and
/// quantiser. Any other encoder records with OBS's own Simple-mode
/// settings whatever is picked here (see `obs::encoder`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObsRecordingQuality {
    /// H.264 at QP 16: what Simple mode's "Indistinguishable" asks for, at a
    /// speed that holds 120 fps.
    /// H.264 at QP 20: about half Standard's size.
    Small,
    #[default]
    Standard,
    /// H.264 at QP 12: about 1.7x Standard's size.
    High,
    /// H.264 4:4:4 at QP 12: full colour resolution.
    Max,
    /// OBS's own Simple-mode "Indistinguishable" setup, as before #1060:
    /// smaller files, but at 1440p it can't keep up with 120 fps on an RTX
    /// 3070 Ti.
    ObsSimple,
}

impl ObsRecordingQuality {
    /// From the settings file's id; anything unknown is the default.
    pub fn from_str_id(id: &str) -> Self {
        match id {
            "small" => Self::Small,
            "high" => Self::High,
            "max" => Self::Max,
            "obs_simple" => Self::ObsSimple,
            _ => Self::Standard,
        }
    }
}

impl ObsConfig {
    pub fn address(&self) -> String {
        format!("ws://{}:{}", self.host, self.port)
    }

    /// Safe to log. The password is reduced to whether one is set at all,
    /// which is the only part of it worth knowing from a log line. No scene/
    /// profile to report any more — `obs::provision` always targets its own
    /// fixed, named profile/scene rather than a configurable one.
    pub fn redacted(&self) -> String {
        format!(
            "ws://{}:{} (password: {})",
            self.host,
            self.port,
            if self.password.is_empty() {
                "none"
            } else {
                "set"
            },
        )
    }
}

// ── Patcher configuration ─────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PatcherConfig {
    pub pre_roll_ticks: i32,
    pub post_roll_ticks: i32,
    pub capture_fps: i32,
    /// OBS mode's own capture rate — separate from `capture_fps` because the
    /// two modes have different constraints entirely. `capture_fps` (via
    /// `mirv_movie_fps`) is non-real-time for frame-sequence/direct-to-video:
    /// each frame just takes however long it takes to render, so 300 costs
    /// nothing there. OBS mode is real time — this drives both OBS's own
    /// `SetVideoSettings` FPS and the game's `fps_max` (see
    /// `final_init_commands`), and has to stay inside whatever the encoder
    /// can actually sustain at the configured resolution or frames get
    /// dropped (confirmed live: 300fps @ 2560x1440 lost 98.5% of frames).
    pub obs_capture_fps: i32,
    /// AGR mode's recorded rate, in frames per game second. `0` (the default)
    /// means `DEFAULT_AGR_FPS` — see `effective_agr_fps`. Its own
    /// setting because the cost is different: an AGR frame is a few KB, so a
    /// preview can drop to 30 while a slow-motion take wants 300.
    #[serde(default)]
    pub agr_fps: i32,
    pub exit_on_finish: bool,
    pub init_commands: Vec<String>,
    pub custom_commands: Vec<CustomCommand>,
    pub pre_roll_seconds: f32,
    pub post_roll_seconds: f32,
    pub record_start_lead: f32,
    pub record_stop_trail: f32,
    pub initial_delay: f32,
    pub fast_forward_speed: f32,
    pub tickrate: f32,
    pub capture_directories: Vec<std::path::PathBuf>,
    /// How this batch records. The authority — `ffmpeg_capture` below is kept
    /// only so older settings files and payloads keep deserialising, and is
    /// reconciled into this by `PatcherConfig::normalise_capture_mode`.
    #[serde(default)]
    pub capture_mode: CaptureMode,
    /// Where OBS is, when `capture_mode` is `Obs`. Ignored otherwise.
    #[serde(default)]
    pub obs: ObsConfig,
    /// Capture straight to video through `mirv_movie_ffmpeg` instead of writing
    /// a BMP frame sequence. See `docs/direct_to_video_capture.md`.
    ///
    /// **Superseded by `capture_mode`.** Retained so settings written by builds
    /// predating the enum still load, and so nothing that already reads this
    /// field silently changes meaning. Kept in step by
    /// `normalise_capture_mode`; do not branch on it in new code.
    pub ffmpeg_capture: bool,
    /// Codec `mirv_movie_ffmpeg` encodes to. Only read when `ffmpeg_capture`
    /// is set.
    pub ffmpeg_capture_codec: CaptureCodec,
    pub resolution_width: i32,
    pub resolution_height: i32,
    pub primary_media_dir: Option<std::path::PathBuf>,
    pub movie_config: String,
    pub save_local_patched_copy: bool,
    /// Run the batch from the hook DLL on the original demos, seeking between
    /// clips, instead of patching a copy of each demo (#434): the default
    /// route. Falls back to patching when the batch can't run that way
    /// (`patch::runtime_batch`); the patch route itself is kept until real
    /// batches have vetted this one.
    #[serde(default = "default_hook_runs_batch")]
    pub hook_runs_batch: bool,
    /// The hook DLL's `ds_capture_stay_behind` for the batch: the game stays
    /// behind the user's windows. Off, it comes to the front while it records,
    /// so the user can watch. Full speed either way
    /// (`ds_capture_run_in_background`).
    #[serde(default = "default_keep_game_behind")]
    pub keep_game_behind: bool,
    /// Render While Capturing (#861): takes render and go while the batch
    /// runs, and the batch holds between clips until they have freed the
    /// room. So the planner may route more blocks to a drive than it holds
    /// now, rather than refusing the batch.
    #[serde(default)]
    pub render_while_capturing: bool,
    /// Gaps between kills inside a clip: kept, or recorded sped up (#831).
    #[serde(default)]
    pub kill_gaps: KillGaps,
    /// Configuration > Players' "Use in the game" box (#428), sent to the
    /// game as `ds_player_overrides` when its pipe first answers.
    /// `None` sends nothing: a config not built from the saved settings.
    #[serde(default)]
    pub player_overrides: Option<bool>,
    pub session_id: String,
    pub hlae_path: String,
    pub game_path: String,
    pub ffmpeg_override_path: Option<String>,
    /// Optional absolute path to `dodstudio_goldsrc_hooks.dll` (the `goldsrc-hooks`
    /// workspace crate's companion DLL for DoD/GoldSrc-specific fixes --
    /// sound/animation corrections while spectating; see that crate's
    /// README). Falls back to `<install dir>/goldsrc-hooks/dodstudio_goldsrc_hooks.dll`
    /// (see `shared::paths::default_goldsrc_hooks_dll_path`) when unset, mirroring
    /// `ffmpeg_override_path`'s "override, else bundled" shape. Injected
    /// alongside `AfxHookGoldSrc.dll` by `build_hlae_process` only if the
    /// resolved file actually exists, so its absence never breaks a capture.
    pub goldsrc_hooks_dll_path: Option<String>,
    pub auto_clear_logs: bool,
    pub auto_clear_temp_demos: bool,
    /// Clear accumulated wall decals ahead of every recorded clip, so the
    /// second and later takes cut from one demo don't start dirty. Runs as a
    /// pre-pass inside `StreamPatcher::patch` — see `decals::decal_strip`.
    #[serde(default = "default_decal_flush")]
    pub decal_flush: bool,
    /// Decal ring size the flush pins `r_decals` to. A sweep costs one injected
    /// message per slot regardless of how dirty the walls actually are, so this
    /// trades injected bytes against how many decals a clip may accumulate
    /// before the ring starts eating its own. NOTHING else in the pipeline may
    /// set `r_decals` — lowering it mid-demo is precisely what strands decals.
    #[serde(default = "default_decal_ring_limit")]
    pub decal_ring_limit: u32,
    /// Horizontal field of view the capture will run at, in degrees. Together
    /// with the frame shape it decides how far off the view axis a flush
    /// position may sit and still be in shot.
    ///
    /// `mirv_fov` in `init_commands` overrides this when present, since that is
    /// the value the engine will actually use and two settings that disagree
    /// would be worse than one.
    #[serde(default = "default_capture_fov")]
    pub capture_fov: f32,
}

fn default_decal_flush() -> bool {
    true
}

fn default_keep_game_behind() -> bool {
    true
}

pub fn default_hook_runs_batch() -> bool {
    true
}

fn default_decal_ring_limit() -> u32 {
    256
}

fn default_capture_fov() -> f32 {
    90.0
}

impl PatcherConfig {
    /// Reconciles `capture_mode` with the legacy `ffmpeg_capture` flag, and
    /// applies the constraints the mode implies.
    ///
    /// Call once, after building a config from settings or a payload, before
    /// anything branches on the mode. Cheap and idempotent.
    ///
    /// Three things happen:
    ///
    /// - A config from an older build has `capture_mode` at its default and
    ///   only `ffmpeg_capture` set. That is promoted, so the enum is right
    ///   without every caller having to know the old field exists.
    /// - `ffmpeg_capture` is then written back from the enum, so the two can
    ///   never disagree for anything still reading it.
    pub fn normalise_capture_mode(&mut self) {
        if self.capture_mode == CaptureMode::FrameSequence && self.ffmpeg_capture {
            self.capture_mode = CaptureMode::DirectToVideo;
        }
        self.ffmpeg_capture = self.capture_mode == CaptureMode::DirectToVideo;
    }

    /// The goldsrc-hooks DLL a launch injects, if one is found: the user's
    /// configured override (Studio -> Configuration -> Paths), then the
    /// bundled default beside this app's own install, then (for anyone who
    /// manually dropped it beside hlae.exe before that setting existed) that
    /// legacy spot.
    pub fn goldsrc_hooks_dll(&self) -> Option<std::path::PathBuf> {
        let hlae_dir = std::path::Path::new(&self.hlae_path).parent();
        self.goldsrc_hooks_dll_path
            .as_ref()
            .map(std::path::PathBuf::from)
            .filter(|p| p.exists())
            .or_else(|| default_goldsrc_hooks_dll_path().filter(|p| p.exists()))
            .or_else(|| {
                hlae_dir
                    .map(|parent| parent.join("dodstudio_goldsrc_hooks.dll"))
                    .filter(|p| p.exists())
            })
    }

    /// The rate AGR mode records at: `agr_fps` when set, otherwise
    /// `DEFAULT_AGR_FPS`. Never `capture_fps`: AGR's rate is its own, and
    /// following a 300 fps Capture FPS made Blender renders far slower.
    pub fn effective_agr_fps(&self) -> i32 {
        if self.agr_fps > 0 {
            self.agr_fps
        } else {
            DEFAULT_AGR_FPS
        }
    }

    /// The settings a launch from this config gives the game, which it only
    /// reads at start. `build_hlae_process` launches with exactly these, and
    /// `launch_settings::compare` checks a running game against them (#666).
    pub fn launch_settings(&self) -> super::launch_settings::LaunchSettings {
        let afx_hook_dll = match std::path::Path::new(&self.hlae_path).parent() {
            Some(parent) => parent.join("AfxHookGoldSrc.dll"),
            None => std::path::PathBuf::from("AfxHookGoldSrc.dll"),
        };
        super::launch_settings::LaunchSettings {
            game_path: self.game_path.clone(),
            game_folder: crate::shared::paths::game_folder(),
            width: self.resolution_width,
            height: self.resolution_height,
            afx_hook_dll,
            goldsrc_hooks_dll: self.goldsrc_hooks_dll(),
            hook_data_dir: crate::shared::paths::get_appdata_dir(),
        }
    }

    pub fn build_hlae_process(&self, extra_engine_args: &str) -> std::process::Command {
        let hlae_exe = &self.hlae_path;
        let hlae_dir = std::path::Path::new(hlae_exe).parent();
        // Every launch-time value comes from here, destructured in full, so a
        // new one can't skip the running-game check (#666).
        let super::launch_settings::LaunchSettings {
            game_path: hl_exe,
            game_folder,
            width,
            height,
            afx_hook_dll: dll_path,
            goldsrc_hooks_dll,
            hook_data_dir,
        } = self.launch_settings();

        // The demo bar's layout with the loading progress controls goes into
        // `<game folder>_addon` here, rather than in any one caller, so every
        // way the app starts the game (a batch, Launch Preview, Launch Game)
        // ships it, and from the user's own layout as it is now (#465).
        crate::demo_bar_res::prepare(&hl_exe, &game_folder);
        // The same for the louder headshot sounds, from the install's own
        // (#1353).
        crate::headshot_louder::prepare(&hl_exe, &game_folder);

        let hook_dll_str = dll_path.to_string_lossy().replace("/", "\\\\");

        // `-hookDllPath` is repeatable on HLAE's `-customLoader` command line
        // (see advancedfx/advancedfx's `hlae/Program.cs`,
        // `ProcessArgsCustomLoader`): each occurrence appends to the inject
        // list rather than replacing it, so both DLLs get injected into the
        // same suspended `hl.exe`, in argument order, before it resumes.
        // goldsrc-hooks (this workspace's `goldsrc-hooks` crate) is optional
        // -- only added if the resolved path actually exists, so a setup
        // without it behaves exactly as before. It's inert unless its own
        // env vars (GOLDSRC_HOOKS_*) are set, which nothing here sets yet --
        // see the crate's README for what it needs to do anything.
        //
        // Resolution order: see `goldsrc_hooks_dll`. The game loads a copy
        // of that file, never the file itself (#1146).
        let goldsrc_hooks_dll_str = goldsrc_hooks_dll.map(|p| {
            crate::sys::hook_copy::for_launch(&p)
                .to_string_lossy()
                .replace("/", "\\\\")
        });

        let program_path_str = hl_exe.replace("/", "\\\\");

        // HLAE's alpha flags, on every `-customLoader` launch without exception.
        //
        // `-afxForceAlpha8` is read by AfxHookGoldSrc.dll off the *game's*
        // command line, not by HLAE.exe. HLAE's own Launch GoldSrc dialog
        // appends it when its alpha box is ticked -- but that dialog is the
        // path we do not use. Under `-customLoader` HLAE composes nothing for
        // us (its `ProcessArgsCustomLoader`, in advancedfx/advancedfx's
        // `hlae/Program.cs`, reads neither the flag nor the dialog's saved
        // `<Launcher><ForceAlpha>`), so unless it is built here the hook never
        // sees it. HLAE's own `-forceAlpha` is a Launcher-mode switch that
        // `-customLoader` does not recognise at all, so passing it would be a
        // silent no-op. Not passed for that reason.
        //
        // `-afxForceAlpha8` TAKES A VALUE. From HLAE's own Launcher.cs, the
        // dialog builds it as:
        //
        //     " -afxForceAlpha8 " + (cfg.ForceAlpha ? 1 : 0).ToString()
        //
        // Passing it bare -- which is what two earlier attempts did -- makes
        // the hook read the following token as its argument, find something
        // that is not `1`, and leave the alpha channel off. That is exactly
        // the observed behaviour: the flag parses, and the captured hudAlpha
        // bitmaps come out byte-for-byte identical to a run without it.
        //
        // `-afxForceAlpha8 1` is the only alpha flag sent. A bisect on the
        // pre-Anniversary build removed one flag per separate-HUD capture
        // (#69): without `-gl`, `-32bpp` or `-afxRenderMode standard` the
        // `hudalpha`, `hudcolor` and `all` streams measured the same, with the
        // same frame count and capture time, and only dropping
        // `-afxForceAlpha8 1` flattened `hudalpha` to 255. The engine already
        // runs OpenGL with a 32-bit framebuffer, and `standard` is HLAE's
        // default render mode. `-afxOptimizeCaptureVis` is left out: it is a
        // visibility optimisation unrelated to alpha, and would be one more
        // variable over the capture itself.
        //
        // NOT gated on a "Separate HUD" setting. One used to exist and gated
        // this from inside `capture_engine`, which meant the two hand-driven
        // launches -- "Launch Game (HLAE)" and Launch Preview, both of which
        // pass through here -- started a session with the alpha buffer off no
        // matter what. A user typing `mirv_movie_separate_hud 1` in the
        // console of such a session got a `hudalpha` stream that is pure
        // white in every frame, an all-opaque matte that `alphamerge` can
        // never turn into transparency, with nothing anywhere reporting a
        // fault. Forcing the alpha bits costs nothing when no HUD stream is
        // being written, and this app cannot know what the user will type
        // mid-session, so the flags go on every launch regardless. The
        // checkbox itself was removed later (there was no meaningful setting
        // behind `mirv_movie_separate_hud` beyond typing it into Initial
        // Commands anyway); see `docs/direct_to_video_capture.md`.
        //
        // `-condebug` is not optional either. It is what makes GoldSrc mirror
        // its console into `qconsole.log`, and the Studio reads that log for
        // per-demo progress, fast-forward-to-clip progress, crash detection and
        // the markers that drive OBS capture — so with it off, those features
        // do not fail loudly, they silently never fire. It lives here rather
        // than in any one caller's `extra_engine_args` so that *every* way the
        // app starts the game gets it: a capture batch, a preview, and Launch
        // Game (which used to ignore the setting altogether, #226).
        //
        // `-game` names the Game folder setting, `dod` by default (#402); the
        // hook DLL reads it back off this command line to find the same
        // folder on disk.
        //
        // `-addons` makes the engine search `dod_addon` ahead of `dod`, which
        // is where DoD Studio's own UI files go (`.res` layouts, menu
        // entries) so the user's own `dod/resource` is never written (#408).
        // Tested live: without it the engine ignores `dod_addon` entirely.
        // The engine names the addon folder after `-game`'s, so another game
        // folder gets its own `<folder>_addon`.
        //
        // `-dodstudio_pipe` names this Studio's own game pipe, so with two
        // Studios open the game asks the one that started it (#1235). The
        // engine skips a flag it doesn't know, and its value, which starts
        // with neither `-` nor `+`.
        //
        // `-demoedit` turns on the demo player's edit row (Master, Events,
        // Save). Both hw.dll builds pass `COM_CheckParm("-demoedit")` to
        // GameUI, which otherwise sizes the bar so that row is cut off. It
        // was on the command line once and fell off when the launchers were
        // unified in 02b43c1; an install with a custom
        // `dod/resource/DemoPlayerDialog.res` shows the row either way.
        //
        // `-noborder` only on the pre-Anniversary build, and only when the
        // window wouldn't fit the screen with its title bar: its client area
        // then loses the caption's rows and every frame gets a black band on
        // top (#1337). The Anniversary build's window isn't capped, and this
        // line also serves Launch Game, Review and Launch Preview, where a
        // borderless window would only lose its title bar.
        let window_args =
            if !crate::sys::packet_limit::is_anniversary(std::path::Path::new(&hl_exe))
                && crate::sys::screen::needs_borderless_window(
                    (width, height),
                    crate::sys::screen::primary_screen_size(),
                )
            {
                crate::log_markdown(&crate::messages::game_window_borderless(width, height));
                "-windowed -noborder"
            } else {
                "-windowed"
            };
        let cmd_line_str = format!(
            "-game {} -insecure -addons -demoedit {} -w {} -h {} -afxForceAlpha8 1 -condebug {} {}",
            game_folder,
            window_args,
            width,
            height,
            crate::sys::studio_pipe::launch_arg(),
            extra_engine_args
        );

        let mut cmd = std::process::Command::new(hlae_exe);
        cmd.args([
            "-customLoader",
            "-noGui",
            "-autoStart",
            "-hookDllPath",
            &hook_dll_str,
        ]);
        // Say either way. "Optional" used to mean this resolved to nothing and
        // the launch proceeded in silence, which is indistinguishable from the
        // DLL loading and doing nothing -- the same log file stays empty and
        // the ds_* commands are equally absent. That cost a live-testing
        // session to diagnose, so the absent case is now a warning naming every
        // path that was tried.
        match &goldsrc_hooks_dll_str {
            Some(extra_dll) => {
                crate::log_markdown(&crate::messages::hooks_injecting(extra_dll));
                cmd.args(["-hookDllPath", extra_dll]);
            }
            None => {
                let shown = |p: Option<std::path::PathBuf>| {
                    p.map_or_else(|| "none".to_string(), |p| p.display().to_string())
                };
                crate::log_markdown(&crate::messages::hook_dll::not_found(
                    shown(
                        self.goldsrc_hooks_dll_path
                            .as_ref()
                            .map(std::path::PathBuf::from),
                    ),
                    shown(default_goldsrc_hooks_dll_path()),
                    shown(hlae_dir.map(|parent| parent.join("dodstudio_goldsrc_hooks.dll"))),
                ));
            }
        }
        cmd.args(["-programPath", &program_path_str, "-cmdLine", &cmd_line_str]);
        cmd.env("SteamAppId", "30");
        // The hook's files (window layout, Demos tab state, players table,
        // analyzer cache, frame times, its log) go in this Studio's own data
        // folder rather than whatever `%APPDATA%` names, so a test Studio's
        // game leaves the user's alone (#1923). HLAE hands its environment
        // on to hl.exe, as it does `SteamAppId`, and the running-game check
        // reads it back from hl.exe's environment (`hook_data_dir_in`).
        cmd.env(crate::shared::paths::HOOK_DATA_DIR_ENV, hook_data_dir);

        if let Some(parent) = std::path::Path::new(hlae_exe).parent() {
            cmd.current_dir(parent);
        }

        cmd
    }

    pub fn calculate_total_capture_duration(&self, base_action_secs: f32) -> f32 {
        self.record_start_lead + base_action_secs + self.record_stop_trail
    }
}

impl Default for PatcherConfig {
    fn default() -> Self {
        Self {
            pre_roll_ticks: 200,
            post_roll_ticks: 60,
            capture_fps: 300,
            obs_capture_fps: 120,
            agr_fps: 0,
            exit_on_finish: true,
            init_commands: Vec::new(),
            custom_commands: Vec::new(),
            pre_roll_seconds: 2.0,
            post_roll_seconds: 0.6,
            record_start_lead: 0.0,
            record_stop_trail: 0.0,
            initial_delay: 3.0,
            fast_forward_speed: 0.05,
            tickrate: 100.0,
            capture_directories: Vec::new(),
            capture_mode: CaptureMode::default(),
            obs: ObsConfig::default(),
            ffmpeg_capture: false,
            ffmpeg_capture_codec: CaptureCodec::default(),
            resolution_width: 1280,
            resolution_height: 720,
            primary_media_dir: None,
            movie_config: String::new(),
            save_local_patched_copy: false,
            hook_runs_batch: default_hook_runs_batch(),
            keep_game_behind: default_keep_game_behind(),
            render_while_capturing: false,
            kill_gaps: KillGaps::default(),
            player_overrides: None,
            session_id: String::new(),
            hlae_path: String::new(),
            game_path: String::new(),
            ffmpeg_override_path: None,
            goldsrc_hooks_dll_path: None,
            auto_clear_logs: false,
            auto_clear_temp_demos: false,
            decal_flush: default_decal_flush(),
            decal_ring_limit: default_decal_ring_limit(),
            capture_fov: default_capture_fov(),
        }
    }
}

// ── Scanner filter rules ──────────────────────────────────────────────────────

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct HighlightRules {
    pub max_time_gap: Option<f32>,
}

// ── Worker event channel types (native-only: require std threading) ───────────

#[derive(Debug, Clone)]
pub enum PatchEvent {
    Starting(usize),
    Progress(String, f32),
    Completed,
    Cancelled,
    Error(String),
}

pub struct CaptureWorker {
    pub receiver: std::sync::mpsc::Receiver<PatchEvent>,
    pub is_running: bool,
    pub cancel_token: Arc<AtomicBool>,
    pub handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(test)]
#[path = "types_capture_codec_tests.rs"]
mod capture_codec_tests;

#[cfg(test)]
#[path = "types_launch_args_tests.rs"]
mod launch_args_tests;

#[cfg(test)]
#[path = "types_visuals_tests.rs"]
mod visuals_tests;
