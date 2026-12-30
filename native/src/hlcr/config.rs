use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::ffmpeg_stall::StallLimit;
use super::renderer::segment_runners::SegmentRunners;
use super::renderer::thread_share::LiveThreadShare;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum RenderCodec {
    /// H.264 on an NVIDIA GPU at a constant QP of 15 (#1853).
    NvencH264,
    /// HEVC on an NVIDIA GPU at a constant QP of 15: the same quality as
    /// `NvencH264` in about 15% smaller files (#1853).
    NvencHevc,
    /// Software libx264 — not in dev's original 3-variant enum. Added to
    /// preserve the Tauri rebuild's deliberate choice (see
    /// docs/archive/tauri_parity_audit.md Area 5) to keep both software and NVENC
    /// H.264 as separate, explicit options rather than picking one.
    H264Software,
    /// ProRes 422 HQ. Keeps the plain name (and the `"prores"` id) because
    /// every settings file, preset and autosave written before the other
    /// profiles existed means HQ by it.
    ProRes,
    /// ProRes 422 (Apple's "standard"): about 2/3 of HQ's size, looking the
    /// same in a game capture. The default for new installs.
    ProRes422,
    /// ProRes 422 LT: about 2/5 of HQ's size.
    ProResLt,
    /// ProRes 4444 without alpha, for the main picture. The HUD stream's
    /// 4444 with alpha is separate and doesn't follow this choice.
    ProRes4444,
    DnxHr,
    /// Lossless. Pairs with the AVI container, HuffYUV's native home and the
    /// one every decoder actually expects it in.
    HuffYuv,
    /// `-c:v rawvideo` — no compression at all, not even the intra-frame
    /// kind HuffYUV does. Same AVI container as HuffYUV, for the same reason.
    /// Packed 4:2:2 (FourCC YUY2). Until #1739 it was planar 4:2:2, which
    /// FFmpeg tags Y42B and neither VEGAS 14 nor 21 imports (measured by
    /// script import, and by drag for VEGAS 14); YUY2 is the same size and
    /// colour and imports in both, so the id and saved settings stay.
    Uncompressed,
    /// Uncompressed RGB (`bgr24`, plain BI_RGB): full colour, 1.5x the size
    /// of `Uncompressed`'s 4:2:2.
    UncompressedRgb,
    /// An escape hatch: `RenderConfig::custom_codec_args` is split on
    /// whitespace and passed to FFmpeg verbatim in place of the `-c:v ...`
    /// block every other variant hardcodes here. For a codec this dropdown
    /// doesn't have yet -- no allow-list, no parsing beyond the split;
    /// FFmpeg itself is the validator, the same way a bad codec typed
    /// directly at a terminal would be. Container is always `.mkv`, which
    /// accepts nearly anything, since there is no way to know what a given
    /// custom codec needs.
    Custom,
    /// "Skip" — leave an OBS take exactly as OBS wrote it: no FFmpeg pass at
    /// all, just a copy into the export pool under the pipeline's naming.
    /// Only for a clip `scanner::clip_is_skip_eligible` admits: an OBS take
    /// whose video carries its own audio, never a take with no sound
    /// (#2300); `run_render_job` rejects it for anything else.
    SourceCopy,
}

/// The colours a render writes when its codec stores YUV (#2128).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenderColours {
    /// Converted with the BT.709 matrix and tagged so: what VEGAS and players
    /// read HD video as. New installs start on it.
    Bt709,
    /// FFmpeg's own conversion, BT.601 with no tags, which Studio always
    /// wrote before the choice existed. VEGAS reads it as BT.709, so
    /// saturated colours shift. An install from before the choice stays on
    /// it, so a project in progress keeps matching clips.
    Untagged,
}

impl RenderColours {
    /// The choice `id` names in the settings file; anything unknown is the
    /// old output, which changes no clip.
    pub fn from_str_id(id: &str) -> Self {
        match id {
            "bt709" => Self::Bt709,
            _ => Self::Untagged,
        }
    }

    /// Inverse of `from_str_id`.
    pub fn to_str_id(self) -> &'static str {
        match self {
            Self::Bt709 => "bt709",
            Self::Untagged => "untagged",
        }
    }

    /// `RenderConfig::colours` for a config saved before it existed.
    fn before_the_choice() -> Self {
        Self::Untagged
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RenderConfig {
    pub ffmpeg_path: String,
    pub source_folder: String,
    #[serde(default)]
    pub export_directories: Vec<PathBuf>,
    pub fps: u32,
    pub target_codec: RenderCodec,
    /// Raw FFmpeg video-codec args (e.g. `-c:v mpeg4 -q:v 3`), only read
    /// when `target_codec` is `RenderCodec::Custom`. `#[serde(default)]` so
    /// a config file written before this field existed still loads.
    #[serde(default)]
    pub custom_codec_args: String,
    /// Configuration > Render's "Colours" (#2128). Studio sets it per job
    /// from Settings as the job starts, like `resumable_renders`.
    #[serde(default = "RenderColours::before_the_choice")]
    pub colours: RenderColours,
    pub max_concurrent_renders: usize,
    /// The render's DoD Studio tag (`clip_id::ClipTag`, #1442), written into
    /// the video's metadata. Per job, like `target_codec`: the scheduler sets
    /// it on each job's own copy of the config. Never saved: an autosaved
    /// batch gets a new tag when its job starts again.
    #[serde(skip)]
    pub clip_tag: Option<String>,
    /// Configuration > Render's "Resumable renders" (#1451): a long take
    /// renders in segments a stopped render resumes from. Off, every render
    /// runs in one piece and reserves and makes room for the clip alone; a
    /// take's stopped segments are removed as it renders. Studio sets it per
    /// job from Settings as the job starts, so a change reaches a running
    /// batch; on unless a saved config says otherwise.
    #[serde(default = "resumable_by_default")]
    pub resumable_renders: bool,
    /// The thread share the render scheduler keeps current while the job
    /// runs (#1512): a segmented render recounts its FFmpeg threads from it
    /// as each segment starts, where `max_concurrent_renders` is the share
    /// the job started with. Per job, never saved; unlinked by default, so
    /// a job nothing schedules keeps its starting share.
    #[serde(skip)]
    pub live_thread_share: LiveThreadShare,
    /// The render runners the scheduler grants the job while it runs
    /// (#1512): a segmented render runs up to that many segments at once.
    /// Per job, never saved; unlinked by default, so a job nothing schedules
    /// runs one segment at a time.
    #[serde(skip)]
    pub segment_runners: SegmentRunners,
    /// How long the render's FFmpeg may stand still before it is ended
    /// (`ffmpeg_stall`). Not a setting: only tests give another figure.
    #[serde(skip)]
    pub stall_limit: StallLimit,
}

/// `RenderConfig::resumable_renders` for a config saved before it existed.
fn resumable_by_default() -> bool {
    true
}

impl RenderCodec {
    /// Maps the frontend's codec-select string values to the enum used by
    /// `run_render_job`. An empty or unrecognized value falls back to the
    /// default for new installs, ProRes 422; `"prores"` is HQ and stays HQ.
    pub fn from_str_id(id: &str) -> Self {
        match id {
            "h264" => Self::H264Software,
            "h264_nvenc" => Self::NvencH264,
            "hevc_nvenc" => Self::NvencHevc,
            "prores" => Self::ProRes,
            "prores_lt" => Self::ProResLt,
            "prores_4444" => Self::ProRes4444,
            "dnxhr" => Self::DnxHr,
            "huffyuv" => Self::HuffYuv,
            "uncompressed" => Self::Uncompressed,
            "uncompressed_rgb" => Self::UncompressedRgb,
            "custom" => Self::Custom,
            "source_copy" => Self::SourceCopy,
            _ => Self::ProRes422,
        }
    }

    /// Inverse of `from_str_id` — round-trips through the same string ids
    /// (not `Debug` formatting) so autosave recovery can parse a persisted
    /// codec back into the enum without a second, drifting mapping.
    pub fn to_str_id(self) -> &'static str {
        match self {
            Self::H264Software => "h264",
            Self::NvencH264 => "h264_nvenc",
            Self::NvencHevc => "hevc_nvenc",
            Self::DnxHr => "dnxhr",
            Self::HuffYuv => "huffyuv",
            Self::Uncompressed => "uncompressed",
            Self::UncompressedRgb => "uncompressed_rgb",
            Self::Custom => "custom",
            Self::ProRes => "prores",
            Self::ProRes422 => "prores_422",
            Self::ProResLt => "prores_lt",
            Self::ProRes4444 => "prores_4444",
            Self::SourceCopy => "source_copy",
        }
    }

    /// `prores_aw`'s `-profile:v` (a number there: 1 LT, 2 standard, 3 HQ,
    /// 4 4444) and the pixel format for a ProRes choice, with its expected
    /// size next to HQ's at the same frame size, for the render reservation
    /// before a render of that profile has finished
    /// (`renderer::job_reservation_estimate`). `prores_aw` renders about 3x
    /// faster than `prores_ks` and scores higher, at 1.2-1.5x the size per
    /// profile (HQ 1.43x, 422 1.36x, LT 1.18x, 4444 1.25x on #1914's clip) (#1854, `docs/intermediate_codec_comparison.md`). Ratios
    /// measured with `prores_aw` on game captures: 422 0.63-0.72x, LT
    /// 0.38-0.42x, 4444 1.31-1.35x (a 1440p 300 fps and a 720p 60 fps
    /// clip; 422 0.65x on #1816's three 1440p clips). The larger figure is
    /// kept, so a borrowed reservation errs big.
    pub fn prores_profile(self) -> Option<(&'static str, &'static str, f64)> {
        match self {
            Self::ProRes => Some(("3", "yuv422p10le", 1.0)),
            Self::ProRes422 => Some(("2", "yuv422p10le", 0.72)),
            Self::ProResLt => Some(("1", "yuv422p10le", 0.42)),
            Self::ProRes4444 => Some(("4", "yuv444p10le", 1.35)),
            _ => None,
        }
    }

    /// Short human-readable label for UI display (e.g. the render job
    /// table's per-job Settings column).
    pub fn label(self) -> &'static str {
        match self {
            Self::H264Software => "H.264 (Software)",
            Self::NvencH264 => "H.264 (NVENC)",
            Self::NvencHevc => "HEVC (NVENC)",
            Self::DnxHr => "DNxHR",
            Self::HuffYuv => "HuffYUV",
            Self::Uncompressed => "Uncompressed 4:2:2",
            Self::UncompressedRgb => "Uncompressed RGB",
            Self::Custom => "Custom",
            Self::ProRes => "ProRes HQ",
            Self::ProRes422 => "ProRes 422",
            Self::ProResLt => "ProRes LT",
            Self::ProRes4444 => "ProRes 4444",
            Self::SourceCopy => "Skip (Keep Original)",
        }
    }
}

impl RenderConfig {
    /// The FFmpeg arguments of a Custom codec render, `None` for another codec.
    pub fn custom_args(&self) -> Option<&str> {
        (self.target_codec == RenderCodec::Custom).then_some(&*self.custom_codec_args)
    }
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            ffmpeg_path: "ffmpeg".to_string(),
            source_folder: "".to_string(),
            export_directories: Vec::new(),
            fps: 300,
            target_codec: RenderCodec::ProRes422,
            custom_codec_args: String::new(),
            colours: RenderColours::Bt709,
            max_concurrent_renders: 2,
            clip_tag: None,
            resumable_renders: true,
            live_thread_share: LiveThreadShare::default(),
            segment_runners: SegmentRunners::default(),
            stall_limit: StallLimit::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_str_id_round_trips_through_every_codec() {
        // to_str_id/from_str_id must stay inverses — autosave recovery
        // (render_manager.rs's recover_render_batch) round-trips a persisted
        // codec through exactly this pair.
        for codec in [
            RenderCodec::NvencH264,
            RenderCodec::NvencHevc,
            RenderCodec::H264Software,
            RenderCodec::ProRes,
            RenderCodec::ProRes422,
            RenderCodec::ProResLt,
            RenderCodec::ProRes4444,
            RenderCodec::DnxHr,
            RenderCodec::HuffYuv,
            RenderCodec::Uncompressed,
            RenderCodec::UncompressedRgb,
            RenderCodec::Custom,
            RenderCodec::SourceCopy,
        ] {
            assert_eq!(RenderCodec::from_str_id(codec.to_str_id()), codec);
            // The enum's own serde form (RenderConfig, autosaves) too.
            let json = serde_json::to_string(&codec).unwrap();
            assert_eq!(serde_json::from_str::<RenderCodec>(&json).unwrap(), codec);
        }
    }

    /// The render row's Settings column tells every choice apart, the two
    /// Uncompressed ones included (#1739).
    #[test]
    fn every_codec_has_its_own_label() {
        let labels: std::collections::HashSet<_> = [
            RenderCodec::NvencH264,
            RenderCodec::NvencHevc,
            RenderCodec::H264Software,
            RenderCodec::ProRes,
            RenderCodec::ProRes422,
            RenderCodec::ProResLt,
            RenderCodec::ProRes4444,
            RenderCodec::DnxHr,
            RenderCodec::HuffYuv,
            RenderCodec::Uncompressed,
            RenderCodec::UncompressedRgb,
            RenderCodec::Custom,
            RenderCodec::SourceCopy,
        ]
        .map(RenderCodec::label)
        .into_iter()
        .collect();
        assert_eq!(labels.len(), 13);
    }

    #[test]
    fn each_colours_choice_round_trips_and_an_unknown_one_is_the_old_output() {
        for colours in [RenderColours::Bt709, RenderColours::Untagged] {
            assert_eq!(RenderColours::from_str_id(colours.to_str_id()), colours);
        }
        assert_eq!(
            RenderColours::from_str_id("a newer build's value"),
            RenderColours::Untagged
        );
    }

    /// New renders are BT.709; a config saved before the choice keeps the
    /// output it had (#2128).
    #[test]
    fn a_config_from_before_the_colours_choice_keeps_the_old_output() {
        let mut saved = serde_json::to_value(RenderConfig::default()).unwrap();
        assert_eq!(saved["colours"], "Bt709");
        saved.as_object_mut().unwrap().remove("colours");
        let read: RenderConfig = serde_json::from_value(saved).unwrap();
        assert_eq!(read.colours, RenderColours::Untagged);
    }

    /// Settings, presets and autosaves written before the other profiles
    /// existed say "prores" (or `ProRes` in serde form): that stays HQ.
    #[test]
    fn old_prores_values_still_mean_hq() {
        assert_eq!(RenderCodec::from_str_id("prores"), RenderCodec::ProRes);
        assert_eq!(
            serde_json::from_str::<RenderCodec>("\"ProRes\"").unwrap(),
            RenderCodec::ProRes
        );
        assert_eq!(RenderCodec::ProRes.prores_profile().unwrap().0, "3");
    }

    #[test]
    fn each_prores_choice_has_its_own_profile() {
        let profile = |c: RenderCodec| c.prores_profile().map(|(p, f, _)| (p, f));
        // `prores_aw`'s profile numbers (#1854).
        assert_eq!(profile(RenderCodec::ProRes), Some(("3", "yuv422p10le")));
        assert_eq!(profile(RenderCodec::ProRes422), Some(("2", "yuv422p10le")));
        assert_eq!(profile(RenderCodec::ProResLt), Some(("1", "yuv422p10le")));
        // No alpha: the main picture is opaque; the HUD stream has its own.
        assert_eq!(profile(RenderCodec::ProRes4444), Some(("4", "yuv444p10le")));
        assert_eq!(profile(RenderCodec::DnxHr), None);
        let ratio = |c: RenderCodec| c.prores_profile().unwrap().2;
        assert!(ratio(RenderCodec::ProResLt) < ratio(RenderCodec::ProRes422));
        assert!(ratio(RenderCodec::ProRes422) < ratio(RenderCodec::ProRes));
        assert!(ratio(RenderCodec::ProRes) < ratio(RenderCodec::ProRes4444));
    }

    #[test]
    fn test_from_str_id_unrecognized_falls_back_to_prores_422() {
        assert_eq!(
            RenderCodec::from_str_id("not_a_real_codec"),
            RenderCodec::ProRes422
        );
        assert_eq!(RenderCodec::from_str_id(""), RenderCodec::ProRes422);
        assert_eq!(RenderConfig::default().target_codec, RenderCodec::ProRes422);
    }

    /// The HEVC NVENC choice (#1853) is its own id, and a saved
    /// `h264_nvenc` still means H.264.
    #[test]
    fn hevc_nvenc_has_its_own_id_and_h264_nvenc_stays_h264() {
        assert_eq!(
            RenderCodec::from_str_id("hevc_nvenc"),
            RenderCodec::NvencHevc
        );
        assert_eq!(
            RenderCodec::from_str_id("h264_nvenc"),
            RenderCodec::NvencH264
        );
        assert_eq!(
            serde_json::from_str::<RenderCodec>("\"NvencH264\"").unwrap(),
            RenderCodec::NvencH264
        );
    }
}
