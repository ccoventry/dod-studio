// studio/src-tauri/src/render_job_codec.rs
//
// One Queued row's codec change (`set_render_job_codec`), and what it writes
// to the crash-recovery file. A child module of `render_manager`, which owns
// the job list; the file's own format and writes are in `render_autosave.rs`.

use super::RenderManager;
use super::autosave::{autosave_entry, save_autosave_to};
use lock_recover::lock_or_recover;
use native::hlcr::config::RenderCodec;
use native::hlcr::scanner::clip_is_skip_eligible;
use native::log_markdown;
use std::path::Path;

impl RenderManager {
    /// `set_render_job_codec`'s work, with the recovery file at `autosave`
    /// (`autosave_path()` in the app, a scratch file in a test). Writes the
    /// file only while a session describes it, so a codec change while Clear
    /// Queue stops the batch (whose session is gone) writes nothing (#1904).
    pub(super) fn set_job_codec(
        &self,
        autosave: &Path,
        job_id: &str,
        requested: RenderCodec,
        custom_codec_args: String,
    ) -> Result<(), String> {
        let mut jobs = lock_or_recover(&self.jobs);
        let Some(job) = jobs.iter_mut().find(|j| j.id == job_id) else {
            return Err(crate::messages::no_such_job(job_id));
        };
        if job.status != "Queued" {
            return Err(crate::messages::job_not_queued(job_id, &job.status));
        }
        if requested == RenderCodec::SourceCopy && !clip_is_skip_eligible(&job.clip) {
            return Err(crate::messages::SKIP_ONLY_FOR_OBS_TAKE.to_string());
        }
        job.codec = requested;
        // Only meaningful when `requested == Custom`, but set unconditionally --
        // the frontend always sends the value that belongs with `codec` (empty
        // for every built-in codec), so there is nothing to special-case here.
        job.custom_codec_args = custom_codec_args;
        log_markdown(&crate::messages::render::job_codec_set(
            job_id,
            requested.to_str_id(),
        ));
        // Into the autosave too, so a crash before this job renders recovers it
        // with the codec it was given, not the batch's (#85).
        if let Some(session) = lock_or_recover(&self.render_session).as_mut()
            && let Some(rj) = autosave_entry(session, &job.clip)
        {
            rj.codec = Some(job.codec.to_str_id().to_string());
            rj.custom_codec_args = Some(job.custom_codec_args.clone());
            save_autosave_to(autosave, session);
        }
        Ok(())
    }
}
