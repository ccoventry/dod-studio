// studio/src-tauri/src/render_job_view.rs
//
// The Render tab's row as the frontend reads it (`get_render_jobs` and every
// event that sends the list): `RenderJobView`, and `to_view`, which builds one
// from a job row. A child module of `render_manager` (declared there with
// `#[path]`), since the job rows' fields are that module's own; moved out of
// it so a new column no longer raises its line ceiling (#2116).

use super::{HistoryEntry, RenderJobRuntime};
use native::hlcr::config::RenderCodec;
use native::hlcr::scanner::{ClipType, clip_is_finished_picture, clip_is_skip_eligible};
use native::hlcr::take_cleanup::attempt_stream;
use native::shared::paths::take_key;
use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct RenderJobView {
    pub id: String,
    pub name: String,
    pub stream: String,
    /// The stream folder inside `take_folder` this job renders from (`all`,
    /// or `hudColor` for a HUD pair): what the take preview (#1069) shows.
    pub stream_folder: String,
    pub frames: usize,
    pub date: String,
    pub status: String,
    pub speed: String,
    pub progress: u32,
    pub error_log: Option<String>,
    /// e.g. "ProRes @ 300fps" — this job's own settings, not the panel's
    /// current ones. A single summary string rather than separate
    /// codec/fps columns so a future new setting doesn't need its own
    /// column too.
    pub settings_summary: String,
    /// Encoded output file, once finished. Empty until then.
    pub output_path: String,
    /// Real size of the encoded file, once finished. `None` otherwise — the
    /// frontend shows a dash rather than a per-row estimate for anything not
    /// yet Finished.
    pub output_size_bytes: Option<u64>,
    /// Source take folder (captured BMPs/WAV) — always known, even before
    /// this job has rendered, so "reveal in Explorer" works pre- and
    /// post-render.
    pub take_folder: String,
    /// The take's key in the project's take index (`session/block`, as
    /// `render_take_finished` sends it), so the frontend can tell whose
    /// highlight a clip is (#429's nameplates). Empty for a take outside a
    /// session folder.
    pub take_key: String,
    /// This job's codec as a `RenderCodec::to_str_id()` value — what
    /// `set_render_job_codec` expects back, and what the frontend checks
    /// against `"source_copy"` to show the Skip toggle as checked.
    pub codec_id: String,
    /// This job's raw custom-codec args, when `codec_id == "custom"` —
    /// empty otherwise. The frontend carries this forward across a Skip
    /// toggle the same way it already does `codec_id`, so unchecking Skip
    /// restores the actual args, not just the fact that the codec was Custom.
    pub custom_codec_args: String,
    /// Whether "Skip (keep original)" is an offerable choice for this job —
    /// only true for an OBS-shaped clip (its own muxed-in audio, not HUD/alpha,
    /// a captured video) or one recorded finished (#1863). `set_render_job_codec` enforces the same rule; this
    /// is what lets the frontend decide whether to show the toggle at all.
    pub skip_available: bool,
    /// Every recorded render of this job's stream of the take, oldest first
    /// (#438).
    pub history: Vec<HistoryEntry>,
    /// When the attempt rendering now started: the history's `started` entry
    /// with this time is in progress, any other `started` one was cut off.
    pub current_attempt: Option<u64>,
    /// Why the take is a partial OBS take (#2110), which the row says; take
    /// cleanup leaves such a take alone. `None` for a whole take.
    pub partial: Option<native::obs::take_state::PartialTake>,
    /// The take has no sound (#2300): the row says so, and the render adds a
    /// silent track.
    pub has_no_sound: bool,
}

impl RenderJobRuntime {
    pub(super) fn to_view(&self) -> RenderJobView {
        let is_source_copy = self.codec == RenderCodec::SourceCopy;
        // Custom's `label()` is just the fixed word "Custom" -- the actual
        // args live in `custom_codec_args`, so the summary has to build them
        // in specially rather than through `label()` alone.
        let codec_label = if is_source_copy && clip_is_finished_picture(&self.clip) {
            crate::messages::render::FINISHED_PICTURE_SUMMARY.to_string()
        } else if self.codec == RenderCodec::Custom {
            format!("Custom ({})", self.custom_codec_args)
        } else {
            self.codec.label().to_string()
        };
        RenderJobView {
            id: self.id.clone(),
            name: self
                .clip
                .clip_name
                .clone()
                .unwrap_or_else(|| self.clip.base_name.clone()),
            stream: if self.clip.clip_type == ClipType::HudOnly {
                "HUD ONLY".to_string()
            } else {
                self.clip.img_folder.clone()
            },
            stream_folder: self.clip.img_folder.clone(),
            frames: self.clip.frame_count,
            date: self.clip.date.clone(),
            status: self.status.clone(),
            speed: self.speed.clone(),
            progress: self.progress,
            error_log: self.error_log.clone(),
            // Skip mode never reads `fps` — showing it would imply a setting
            // that has no effect on a plain file copy. Nor does a captured
            // video, which carries its own rate.
            settings_summary: if is_source_copy || self.clip.video_file.is_some() {
                codec_label
            } else {
                match self.take_fps {
                    Some(fps) => format!("{} @ {}fps (as captured)", codec_label, fps),
                    None => format!("{} @ {}fps (Render Settings)", codec_label, self.fps),
                }
            },
            output_path: self.output_path.clone(),
            output_size_bytes: self.output_size_bytes,
            take_folder: self.clip.take_folder.clone(),
            take_key: take_key(std::path::Path::new(&self.clip.take_folder)).unwrap_or_default(),
            codec_id: self.codec.to_str_id().to_string(),
            custom_codec_args: self.custom_codec_args.clone(),
            skip_available: clip_is_skip_eligible(&self.clip),
            history: {
                let stream = attempt_stream(&self.clip);
                self.history
                    .iter()
                    .filter(|h| h.attempt.stream == stream)
                    .cloned()
                    .collect()
            },
            current_attempt: self.current_attempt,
            partial: self.clip.partial,
            has_no_sound: self.clip.has_no_sound,
        }
    }
}
