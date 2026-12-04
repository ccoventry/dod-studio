//! Configuration > Paths' FFmpeg as Settings has it now (#1658). A render
//! batch used to keep the FFmpeg path resolved when its takes were queued, so
//! Retry and Reset kept failing "FFmpeg not found" after the user fixed the
//! setting, until Clear Queue and a rescan. Start and each scheduler pass
//! read it again, the way the export folders (#1430, `render_export_dirs.rs`)
//! are followed. A picked path whose file is gone is not an error when
//! another FFmpeg exists (the bundled one, then the Windows PATH): renders use
//! it, and the activity log and one toast per batch say so. Only with no
//! other FFmpeg do renders fail, naming the picked path.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use lock_recover::{read_or_recover, write_or_recover};
use native::hlcr::config::RenderConfig;
use native::shared::hlae_ffmpeg::resolve_absolute;
use tauri::{AppHandle, Emitter};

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

/// The FFmpeg renders run for a Settings value, and the picked path that is
/// not there, when it isn't.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub path: String,
    pub missing: Option<String>,
}

/// What renders run for the Settings value `setting`: a picked file as it is,
/// a one-word name (`ffmpeg.exe`) found on the Windows PATH, else the bundled
/// or PATH FFmpeg with `missing` set. With none of those the picked path
/// stays, so the render fails naming it.
pub(crate) fn choose(setting: &Option<String>) -> Choice {
    let fallback = resolve_ffmpeg(None).to_string_lossy().into_owned();
    let Some(picked) = setting.as_deref().map(str::trim).filter(|p| !p.is_empty()) else {
        return Choice {
            path: fallback,
            missing: None,
        };
    };
    let one_word = std::path::Path::new(picked).components().count() == 1;
    if std::path::Path::new(picked).is_file() || picked == "ffmpeg" {
        return Choice {
            path: picked.to_string(),
            missing: None,
        };
    }
    if one_word && let Some(found) = resolve_absolute(picked) {
        return Choice {
            path: found.to_string_lossy().into_owned(),
            missing: None,
        };
    }
    let has_fallback = fallback != "ffmpeg" || resolve_absolute("ffmpeg").is_some();
    Choice {
        path: if has_fallback {
            fallback
        } else {
            picked.to_string()
        },
        missing: Some(picked.to_string()),
    }
}

/// [`choose`]'s path alone: what the queue, a recovered batch and Start use.
pub(crate) fn path_for_setting(setting: &Option<String>) -> String {
    choose(setting).path
}

/// A picked FFmpeg that is not there, said once in the activity log and as
/// one toast (the Render tab listens for the event).
fn announce_missing(app: &AppHandle, choice: &Choice) {
    let Some(picked) = &choice.missing else {
        return;
    };
    let using = (choice.path != *picked).then_some(choice.path.as_str());
    native::log_markdown(&crate::messages::render::ffmpeg_pick_missing(picked, using));
    let _ = app.emit(
        "render_ffmpeg_missing",
        serde_json::json!({ "picked": picked, "using": using }),
    );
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

    /// Start: says so when the FFmpeg picked in Settings is not there.
    pub fn announce_for_batch(&self, app: &AppHandle) {
        if let (_, Some(setting)) = self.snapshot() {
            announce_missing(app, &choose(&setting));
        }
    }

    /// Follows the setting for one render batch that started on `started_with`.
    pub fn follow(&self, started_with: &str) -> FfmpegInUse {
        FfmpegInUse {
            live: self.clone(),
            seen: None,
            known: None,
            path: started_with.to_string(),
        }
    }
}

/// An FFmpeg change a pass took.
pub(crate) struct Change {
    pub old: String,
    pub now: Choice,
}

/// The FFmpeg one render batch runs, following [`LiveFfmpegPath`].
pub(crate) struct FfmpegInUse {
    live: LiveFfmpegPath,
    /// The change count last taken; none at first, so the first pass always
    /// compares (a save between Start and the scheduler is not missed).
    seen: Option<u64>,
    known: Option<Choice>,
    path: String,
}

impl FfmpegInUse {
    /// Puts the FFmpeg for renders starting now into `config` and returns the
    /// change when there is one: once per pass for every job of it. The path
    /// is worked out here, with no lock held.
    pub fn apply(&mut self, config: &mut RenderConfig) -> Option<Change> {
        let (count, setting) = self.live.snapshot();
        let setting = setting?;
        if self.seen == Some(count) {
            return None;
        }
        self.seen = Some(count);
        let now = choose(&setting);
        let differs = match self.known.replace(now.clone()) {
            Some(before) => before != now,
            None => now.path != self.path,
        };
        if !differs {
            return None;
        }
        self.path = now.path.clone();
        let old = std::mem::replace(&mut config.ffmpeg_path, now.path.clone());
        Some(Change { old, now })
    }

    /// [`apply`](Self::apply), logging the swap and the new FFmpeg's version
    /// line (as a batch's start does, #1492) on the blocking pool.
    pub fn apply_logged(&mut self, app: &AppHandle, config: &mut RenderConfig, resumable: bool) {
        if let Some(change) = self.apply(config) {
            native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                &change.old,
                &change.now.path,
            ));
            announce_missing(app, &change.now);
            let now = change.now.path;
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

    const GONE: &str = "Z:/no-such-drive/ffmpeg.exe";

    #[test]
    fn the_queued_path_stands_until_settings_are_read() {
        let live = LiveFfmpegPath::default();
        let mut queued = "queued.exe".to_string();
        live.refresh(&mut queued);
        assert_eq!(queued, "queued.exe");
        let mut config = RenderConfig::default();
        assert!(live.follow("queued.exe").apply(&mut config).is_none());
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
            ffmpeg_path: path_for_setting(&None),
            ..RenderConfig::default()
        };
        let mut follower = live.follow(&config.ffmpeg_path);
        assert!(follower.apply(&mut config).is_none());
        let picked = existing_file();
        live.saved(&Some(picked.clone()));
        let change = follower.apply(&mut config).expect("a change");
        assert_eq!(change.now.path, picked);
        assert_eq!(config.ffmpeg_path, picked);
        assert!(follower.apply(&mut config).is_none(), "taken once");
    }

    /// Start read the old setting, the user saved a new one before the
    /// scheduler's first pass: that pass takes it.
    #[test]
    fn a_save_between_start_and_the_first_pass_is_not_missed() {
        let live = LiveFfmpegPath::default();
        live.saved(&None);
        let mut config = RenderConfig {
            ffmpeg_path: path_for_setting(&None),
            ..RenderConfig::default()
        };
        live.saved(&Some(existing_file()));
        let mut follower = live.follow(&config.ffmpeg_path);
        assert!(follower.apply(&mut config).is_some());
        assert_eq!(config.ffmpeg_path, existing_file());
    }

    /// A picked file that is not there does not fail renders another FFmpeg
    /// can run: the bundled or PATH one is used and the pick is reported.
    /// With none to fall back to, the picked path stays so the render names it.
    #[test]
    fn a_missing_picked_file_falls_back_and_is_reported() {
        let choice = choose(&Some(GONE.to_string()));
        assert_eq!(choice.missing.as_deref(), Some(GONE));
        let fallback = path_for_setting(&None);
        let has_fallback = fallback != "ffmpeg" || resolve_absolute("ffmpeg").is_some();
        if has_fallback {
            assert_eq!(choice.path, fallback);
        } else {
            assert_eq!(choice.path, GONE);
        }
        assert_eq!(choose(&Some(existing_file())).missing, None);
    }

    /// A refresh and a recovered batch use the same rule.
    #[test]
    fn a_stale_setting_does_not_read_as_a_change_since_queueing() {
        let live = LiveFfmpegPath::default();
        live.saved(&Some(GONE.to_string()));
        let mut queued = path_for_setting(&Some(GONE.to_string()));
        let before = queued.clone();
        live.refresh(&mut queued);
        assert_eq!(queued, before);
    }

    #[test]
    fn a_one_word_name_is_looked_up_on_the_path_and_no_override_means_bundled_or_path() {
        assert_eq!(
            path_for_setting(&Some("  ".to_string())),
            path_for_setting(&None)
        );
        let named = choose(&Some("ffmpeg.exe".to_string()));
        match resolve_absolute("ffmpeg.exe") {
            Some(found) => assert_eq!(named.path, found.to_string_lossy()),
            None => assert!(named.missing.is_some()),
        }
    }
}
