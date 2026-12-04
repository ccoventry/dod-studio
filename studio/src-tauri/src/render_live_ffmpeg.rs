//! Configuration › Paths' FFmpeg as Settings has it now (#1658). A render
//! batch used to keep the FFmpeg path resolved when its takes were queued, so
//! Retry and Reset kept failing "FFmpeg not found" after the user fixed the
//! setting, until Clear Queue and a rescan. Start and each render as it
//! starts read it again, the way the export folders (#1430) and "Resumable
//! renders" (#1451) are followed.

use std::sync::{Arc, RwLock};

use crate::render_manager::resolve_ffmpeg;
use lock_recover::{read_or_recover, write_or_recover};

/// The override Settings saved last: `None` until Settings load, when the
/// path a batch was queued with stands; `Some(None)` is "no override".
#[derive(Clone, Default)]
pub(crate) struct LiveFfmpegPath(Arc<RwLock<Option<Option<String>>>>);

impl LiveFfmpegPath {
    /// Settings were loaded or saved with `override_path`. Returns whether
    /// that changed it, for the activity log.
    pub fn saved(&self, override_path: &Option<String>) -> bool {
        let mut slot = write_or_recover(&self.0);
        let changed = slot.as_ref().is_some_and(|old| old != override_path);
        *slot = Some(override_path.clone());
        changed
    }

    /// `queued` becomes the FFmpeg Settings has now, and the swap is logged.
    pub fn refresh(&self, queued: &mut String) {
        let now = self.resolve(queued);
        if now != *queued {
            native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                queued, &now,
            ));
            *queued = now;
        }
    }

    /// The FFmpeg a render starting now runs: the setting resolved now (the
    /// file may have appeared or gone since it was saved), or `queued` while
    /// Settings have not been read.
    pub fn resolve(&self, queued: &str) -> String {
        match &*read_or_recover(&self.0) {
            Some(setting) => resolve_ffmpeg(setting.as_ref())
                .to_string_lossy()
                .into_owned(),
            None => queued.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn existing_file() -> String {
        let p: PathBuf = std::env::current_exe().unwrap();
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn the_queued_path_stands_until_settings_are_read() {
        assert_eq!(
            LiveFfmpegPath::default().resolve("queued.exe"),
            "queued.exe"
        );
    }

    /// The bug: a path queued as `ffmpeg` is replaced by the one chosen later.
    #[test]
    fn a_path_picked_after_queueing_reaches_the_next_render() {
        let live = LiveFfmpegPath::default();
        let scheduler_side = live.clone();
        assert!(!live.saved(&None), "the first read is no change");
        let picked = existing_file();
        assert!(live.saved(&Some(picked.clone())));
        assert_eq!(scheduler_side.resolve("ffmpeg"), picked);
        assert!(!live.saved(&Some(picked)), "the same value is no change");
    }
}
