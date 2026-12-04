//! Configuration > Paths' FFmpeg as Settings has it now (#1658). A render
//! batch used to keep the FFmpeg path resolved when its takes were queued, so
//! Retry and Reset kept failing "FFmpeg not found" after the user fixed the
//! setting, until Clear Queue and a rescan. Start and each scheduler pass
//! read it again, the way the export folders (#1430, `render_export_dirs.rs`)
//! are followed. A path the user picked is used as it is: when the file has
//! gone (an unplugged drive), renders fail with "FFmpeg not found at: <path>"
//! rather than quietly running some other FFmpeg.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use lock_recover::{read_or_recover, write_or_recover};
use native::hlcr::config::RenderConfig;

/// Resolve the FFmpeg binary path using the same fallback chain as the
/// legacy `settings::resolve_ffmpeg_path()`: override (when it exists) ->
/// bundled local -> system PATH.
pub(crate) fn resolve_ffmpeg(override_path: Option<&String>) -> PathBuf {
    if let Some(p) = override_path {
        let pb = PathBuf::from(p);
        if !p.trim().is_empty() && pb.exists() {
            return pb;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let local = parent.join("local/tools/ffmpeg.exe");
        if local.exists() {
            return local;
        }
    }
    PathBuf::from("ffmpeg")
}

/// The FFmpeg a render runs for the Settings value `setting`: a picked path
/// as it is, the bundled or PATH one when none is picked.
pub(crate) fn path_for_setting(setting: &Option<String>) -> String {
    match setting.as_deref().map(str::trim) {
        Some(picked) if !picked.is_empty() => picked.to_string(),
        _ => resolve_ffmpeg(None).to_string_lossy().into_owned(),
    }
}

/// What Settings saved last, with how many times it has changed. The setting
/// is `None` until Settings load, when the path a batch was queued with
/// stands; `Some(None)` is "no override".
#[derive(Clone, Default)]
pub(crate) struct LiveFfmpegPath(Arc<RwLock<(u64, Option<Option<String>>)>>);

impl LiveFfmpegPath {
    /// Settings were loaded or saved with `setting`. Returns whether that
    /// changed it, for the activity log.
    pub fn saved(&self, setting: &Option<String>) -> bool {
        let mut live = write_or_recover(&self.0);
        let changed = live.1.as_ref().is_some_and(|old| old != setting);
        if changed {
            live.0 += 1;
        }
        live.1 = Some(setting.clone());
        changed
    }

    /// Cloned out so no lock is held while the path is worked out.
    fn snapshot(&self) -> (u64, Option<Option<String>>) {
        read_or_recover(&self.0).clone()
    }

    /// `queued` becomes the FFmpeg Settings has now, and the swap is logged.
    pub fn refresh(&self, queued: &mut String) {
        if let (_, Some(setting)) = self.snapshot() {
            let now = path_for_setting(&setting);
            if now != *queued {
                native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                    queued, &now,
                ));
                *queued = now;
            }
        }
    }

    /// Follows the setting for one render batch that started on `started_with`.
    pub fn follow(&self, started_with: &str) -> FfmpegInUse {
        FfmpegInUse {
            live: self.clone(),
            seen: self.snapshot().0,
            path: started_with.to_string(),
        }
    }
}

/// The FFmpeg one render batch runs, following [`LiveFfmpegPath`].
pub(crate) struct FfmpegInUse {
    live: LiveFfmpegPath,
    /// The change count last taken.
    seen: u64,
    path: String,
}

impl FfmpegInUse {
    /// Puts the FFmpeg for renders starting now into `config` and returns the
    /// path it replaced when that differs (for the activity log): a change
    /// saved since the last look is taken, once per pass for every job of it.
    /// The path is worked out here, with no lock held.
    pub fn apply(&mut self, config: &mut RenderConfig) -> Option<String> {
        let (count, setting) = self.live.snapshot();
        if count != self.seen {
            self.seen = count;
            if let Some(setting) = setting {
                let now = path_for_setting(&setting);
                if now != self.path {
                    let old = std::mem::replace(&mut self.path, now);
                    config.ffmpeg_path = self.path.clone();
                    return Some(old);
                }
            }
        }
        None
    }
}

impl FfmpegInUse {
    /// [`apply`](Self::apply), logging the swap and the new FFmpeg's version
    /// line (as a batch's start does, #1492) on the blocking pool.
    pub fn apply_logged(&mut self, config: &mut RenderConfig, resumable: bool) {
        if let Some(old) = self.apply(config) {
            native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                &old,
                &config.ffmpeg_path,
            ));
            let now = config.ffmpeg_path.clone();
            tokio::task::spawn_blocking(move || {
                native::log_markdown(&native::hlcr::renderer::render_batch_start_line(
                    &now, resumable,
                ));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that exists, standing in for a picked ffmpeg.exe.
    fn existing_file() -> String {
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn the_queued_path_stands_until_settings_are_read() {
        let live = LiveFfmpegPath::default();
        let mut queued = "queued.exe".to_string();
        live.refresh(&mut queued);
        assert_eq!(queued, "queued.exe");
        let mut config = RenderConfig::default();
        let mut follower = live.follow("queued.exe");
        assert_eq!(follower.apply(&mut config), None);
    }

    #[test]
    fn saved_counts_only_a_different_value() {
        let live = LiveFfmpegPath::default();
        assert!(!live.saved(&None), "the first read is no change");
        assert!(!live.saved(&None));
        assert!(live.saved(&Some(existing_file())));
        assert!(!live.saved(&Some(existing_file())));
    }

    /// The bug: a path queued as `ffmpeg` is replaced by the one chosen later,
    /// for the renders a running batch starts next, once.
    #[test]
    fn a_path_picked_after_queueing_reaches_the_next_pass_once() {
        let live = LiveFfmpegPath::default();
        live.saved(&None);
        let mut config = RenderConfig {
            ffmpeg_path: "ffmpeg".to_string(),
            ..RenderConfig::default()
        };
        let mut follower = live.follow("ffmpeg");
        assert_eq!(follower.apply(&mut config), None);
        let picked = existing_file();
        live.saved(&Some(picked.clone()));
        assert_eq!(follower.apply(&mut config), Some("ffmpeg".to_string()));
        assert_eq!(config.ffmpeg_path, picked);
        assert_eq!(follower.apply(&mut config), None, "taken once");
    }

    /// A picked file that is not there is not swapped for another FFmpeg: the
    /// render fails naming it.
    #[test]
    fn a_picked_file_that_is_missing_is_used_as_it_is() {
        let gone = "Z:/no-such-drive/ffmpeg.exe".to_string();
        assert_eq!(path_for_setting(&Some(gone.clone())), gone);
        let live = LiveFfmpegPath::default();
        live.saved(&None);
        let mut queued = existing_file();
        live.saved(&Some(gone.clone()));
        live.refresh(&mut queued);
        assert_eq!(queued, gone);
    }

    #[test]
    fn no_override_means_bundled_or_path() {
        assert_eq!(
            path_for_setting(&Some("  ".to_string())),
            path_for_setting(&None)
        );
    }
}
