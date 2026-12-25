//! Configuration > Paths' FFmpeg as Settings has it now (#1658). A render
//! batch used to keep the FFmpeg path resolved when its takes were queued, so
//! Retry and Reset kept failing "FFmpeg not found" after the user fixed the
//! setting, until Clear Queue and a rescan. Start and each scheduler pass
//! read it again, the way the export folders (#1430, `render_export_dirs.rs`)
//! are followed. A picked path whose file is gone is not an error when
//! another FFmpeg exists (the bundled one, then the Windows PATH): renders use
//! it, and the activity log and one toast per batch say so. Only with no
//! other FFmpeg do renders fail, naming the picked path.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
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
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Choice {
    pub path: String,
    pub missing: Option<String>,
    /// For a missing pick that fell back to the bare `ffmpeg`: the PATH file
    /// that runs, for the warning to name (#1658).
    pub using: Option<String>,
}

/// [`choose_with`] on this machine: the bundled or PATH FFmpeg as the
/// fallback, and the Windows PATH for a one-word name. Stats the disk and
/// walks PATH, so not from a lock or an async worker.
pub(crate) fn choose(setting: &Option<String>) -> Choice {
    let fallback = resolve_ffmpeg(None).to_string_lossy().into_owned();
    let has_fallback = fallback != "ffmpeg" || resolve_absolute("ffmpeg").is_some();
    choose_with(setting, &fallback, has_fallback, &|name| {
        resolve_absolute(name).map(|p| p.to_string_lossy().into_owned())
    })
}

/// What renders run for the Settings value `setting`: nothing picked (or the
/// bare default `ffmpeg`, any case) is `fallback`; a picked file is used as
/// it is; a one-word name (`ffmpeg.exe`) is what `on_path` finds; a pick that
/// is not there falls back with `missing` set, or, when `has_fallback` is
/// false, stays so the render fails naming it.
pub(crate) fn choose_with(
    setting: &Option<String>,
    fallback: &str,
    has_fallback: bool,
    on_path: &dyn Fn(&str) -> Option<String>,
) -> Choice {
    let picked = setting.as_deref().map(str::trim).unwrap_or_default();
    if picked.is_empty() || picked.eq_ignore_ascii_case("ffmpeg") {
        return Choice {
            path: fallback.to_string(),
            missing: None,
            ..Default::default()
        };
    }
    let found = |path: String| Choice {
        path,
        missing: None,
        ..Default::default()
    };
    if std::path::Path::new(picked).is_file() {
        return found(picked.to_string());
    }
    if std::path::Path::new(picked).components().count() == 1
        && let Some(on_path) = on_path(picked)
    {
        return found(on_path);
    }
    Choice {
        path: if has_fallback { fallback } else { picked }.to_string(),
        missing: Some(picked.to_string()),
        using: (has_fallback && fallback == "ffmpeg")
            .then(|| on_path("ffmpeg"))
            .flatten(),
    }
}

/// [`choose`]'s path alone: what the queue and a recovered batch use.
pub(crate) fn path_for_setting(setting: &Option<String>) -> String {
    choose(setting).path
}

/// Whether a render with `path` for its FFmpeg finds a file to start. Only the
/// bare `ffmpeg` is looked up (the renderer refuses any other name that isn't
/// a file): on PATH, or in Studio's own folder `studio_dir`, where Windows
/// looks as well.
fn can_start(path: &str, studio_dir: Option<&Path>) -> bool {
    if path != "ffmpeg" {
        return Path::new(path).is_file();
    }
    resolve_absolute(path).is_some()
        || studio_dir.is_some_and(|dir| dir.join("ffmpeg.exe").is_file())
}

/// Whether renders would find an FFmpeg with `ffmpeg_path` in Configuration >
/// Paths. "Finish clips automatically" (#440) asks before it queues a batch's
/// takes: with none, every one of them would fail.
#[tauri::command]
pub async fn render_ffmpeg_found(ffmpeg_path: Option<String>) -> Result<bool, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let exe = std::env::current_exe().ok();
        let studio_dir = exe.as_deref().and_then(Path::parent);
        can_start(&choose(&ffmpeg_path).path, studio_dir)
    }))
    .await
}

/// Whether `choice` is a missing pick not yet said, given the last one said:
/// once per distinct choice, not once per Start (Render While Capturing
/// starts a batch per clip). A working pick forgets it, so breaking again
/// says it again.
fn should_announce(last: &mut Option<Choice>, choice: &Choice) -> bool {
    if choice.missing.is_none() {
        *last = None;
        return false;
    }
    if last.as_ref() == Some(choice) {
        return false;
    }
    *last = Some(choice.clone());
    true
}

/// A picked FFmpeg that is not there, said in the activity log and as one
/// toast (the Render tab listens for the event).
fn announce_missing(app: &AppHandle, choice: &Choice) {
    let Some(picked) = &choice.missing else {
        return;
    };
    let using = (choice.path != *picked).then(|| choice.using.as_deref().unwrap_or(&choice.path));
    native::log_markdown(&crate::messages::render::ffmpeg_pick_missing(picked, using));
    let _ = app.emit(
        "render_ffmpeg_missing",
        serde_json::json!({ "picked": picked, "using": using }),
    );
}

/// What Settings saved last, with how many times it has changed, and what
/// was last announced as missing. The setting is `None` until Settings load,
/// when the path a batch was queued with stands; `Some(None)` is "no
/// override".
#[derive(Clone, Default)]
pub(crate) struct LiveFfmpegPath {
    setting: Arc<RwLock<(u64, Option<Option<String>>)>>,
    announced: Arc<Mutex<Option<Choice>>>,
}

impl LiveFfmpegPath {
    /// Settings were loaded or saved with `setting`. Returns whether that
    /// changed it, for the activity log.
    pub fn saved(&self, setting: &Option<String>) -> bool {
        let mut live = write_or_recover(&self.setting);
        let changed = live.1.as_ref().is_some_and(|old| old != setting);
        if changed {
            live.0 += 1;
        }
        live.1 = Some(setting.clone());
        changed
    }

    /// Cloned out so no lock is held while the path is worked out.
    fn snapshot(&self) -> (u64, Option<Option<String>>) {
        read_or_recover(&self.setting).clone()
    }

    /// Whether `choice` is a missing pick this run has not said yet.
    fn take_announce(&self, choice: &Choice) -> bool {
        should_announce(&mut lock_or_recover(&self.announced), choice)
    }

    /// Start, off the async worker (it stats the disk and walks PATH): `config`
    /// takes the FFmpeg Settings has now (the change since queueing is logged),
    /// a missing pick is said once (log and toast), and the batch gets the
    /// follower for the rest of its run. One look at Settings, one `choose`.
    pub async fn start(
        self,
        say: &(dyn Fn(&Choice) + Sync),
        config: RenderConfig,
    ) -> Result<(RenderConfig, FfmpegInUse), String> {
        let (config, follower, say_now) = tokio::task::spawn_blocking(move || {
            let (config, follower, choice) = self.start_blocking(config);
            let say_now = choice.filter(|c| self.take_announce(c));
            (config, follower, say_now)
        })
        .await
        .map_err(|e| e.to_string())?;
        if let Some(choice) = say_now {
            say(&choice);
        }
        Ok((config, follower))
    }

    /// [`start`](Self::start) saying a missing pick as the app does.
    pub async fn start_for(
        self,
        app: &AppHandle,
        config: RenderConfig,
    ) -> Result<(RenderConfig, FfmpegInUse), String> {
        self.start(&|c| announce_missing(app, c), config).await
    }

    /// [`start`](Self::start) without the announcing: the config, the
    /// follower seeded with the choice made, and that choice (none before
    /// Settings load, when the queued path stands).
    pub(crate) fn start_blocking(
        &self,
        mut config: RenderConfig,
    ) -> (RenderConfig, FfmpegInUse, Option<Choice>) {
        let (count, setting) = self.snapshot();
        let choice = setting.map(|setting| choose(&setting));
        if let Some(choice) = &choice
            && choice.path != config.ffmpeg_path
        {
            native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                &config.ffmpeg_path,
                &choice.path,
            ));
            config.ffmpeg_path = choice.path.clone();
        }
        let follower = FfmpegInUse {
            live: self.clone(),
            seen: Some(count),
            known: choice.clone(),
            path: config.ffmpeg_path.clone(),
        };
        (config, follower, choice)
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
    /// The change count last taken.
    seen: Option<u64>,
    /// The choice last taken, so a pick that goes missing is a change even
    /// when the FFmpeg that runs is the same.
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

    /// [`apply_logged`](Self::apply_logged) saying a missing pick as the app does.
    pub fn apply_for(&mut self, app: &AppHandle, config: &mut RenderConfig, resumable: bool) {
        self.apply_logged(&|c| announce_missing(app, c), config, resumable);
    }

    /// [`apply`](Self::apply), logging the swap and the new FFmpeg's version
    /// line (as a batch's start does, #1492) on the blocking pool when the
    /// FFmpeg that runs changed, and a missing pick once.
    pub fn apply_logged(
        &mut self,
        say: &(dyn Fn(&Choice) + Sync),
        config: &mut RenderConfig,
        resumable: bool,
    ) {
        let Some(change) = self.apply(config) else {
            return;
        };
        if self.live.take_announce(&change.now) {
            say(&change.now);
        }
        if change.old != change.now.path {
            native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                &change.old,
                &change.now.path,
            ));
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

    fn none_on_path(_: &str) -> Option<String> {
        None
    }

    /// A manager's view with Settings read as `setting`, and the batch's
    /// config and follower as Start makes them.
    fn started(
        setting: Option<Option<String>>,
        queued: &str,
    ) -> (LiveFfmpegPath, RenderConfig, FfmpegInUse) {
        let live = LiveFfmpegPath::default();
        if let Some(setting) = setting {
            live.saved(&setting);
        }
        let config = RenderConfig {
            ffmpeg_path: queued.to_string(),
            ..RenderConfig::default()
        };
        let (config, follower, _) = live.start_blocking(config);
        (live, config, follower)
    }

    #[test]
    fn the_queued_path_stands_until_settings_are_read() {
        let (_, mut config, mut follower) = started(None, "queued.exe");
        assert_eq!(config.ffmpeg_path, "queued.exe");
        assert!(follower.apply(&mut config).is_none());
    }

    /// Start takes the setting over the path the takes were queued with.
    #[test]
    fn start_uses_the_setting_not_the_path_queued_with() {
        let (_, config, _) = started(Some(Some(existing_file())), "ffmpeg");
        assert_eq!(config.ffmpeg_path, existing_file());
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
        let (live, mut config, mut follower) = started(Some(None), "ffmpeg");
        assert!(follower.apply(&mut config).is_none());
        live.saved(&Some(existing_file()));
        let change = follower.apply(&mut config).expect("a change");
        assert_eq!(change.now.path, existing_file());
        assert_eq!(config.ffmpeg_path, existing_file());
        assert!(follower.apply(&mut config).is_none(), "taken once");
    }

    /// Start read one setting, the user saved another before the scheduler's
    /// first pass: that pass takes it.
    #[test]
    fn a_save_between_start_and_the_first_pass_is_not_missed() {
        let (live, mut config, mut follower) = started(Some(None), "ffmpeg");
        live.saved(&Some(existing_file()));
        assert!(follower.apply(&mut config).is_some());
        assert_eq!(config.ffmpeg_path, existing_file());
    }

    /// Start read "no override"; before the first pass the user saves a path
    /// with a typo. The FFmpeg that runs is the same, but the pick is
    /// reported.
    #[test]
    fn a_pick_that_goes_missing_after_start_is_reported_though_the_ffmpeg_is_the_same() {
        let (live, mut config, mut follower) = started(Some(None), "ffmpeg");
        live.saved(&Some(GONE.to_string()));
        let change = follower.apply(&mut config).expect("a change");
        assert_eq!(change.now.missing.as_deref(), Some(GONE));
    }

    /// The finish step's question, answered as the renderer would: a file by
    /// its path, or the bare `ffmpeg` beside Studio's exe, but no other bare
    /// name there and no path to nothing.
    #[test]
    fn a_render_can_start_only_an_ffmpeg_that_is_there() {
        assert!(can_start(&existing_file(), None));
        assert!(!can_start(GONE, None));
        let dir = crate::test_support::Scratch::new("ffmpeg_beside_studio");
        std::fs::write(dir.path().join("ffmpeg.exe"), b"").unwrap();
        assert!(can_start("ffmpeg", Some(dir.path())));
        assert!(!can_start("ffmpeg.exe", Some(dir.path())));
        assert!(!can_start("dodstudio-no-such-program", Some(dir.path())));
    }

    #[test]
    fn nothing_picked_or_the_default_name_is_the_fallback_in_any_case() {
        for setting in [
            None,
            Some(String::new()),
            Some("  ".into()),
            Some("FFmpeg".into()),
        ] {
            assert_eq!(
                choose_with(&setting, "fb", true, &none_on_path),
                Choice {
                    path: "fb".into(),
                    missing: None,
                    ..Default::default()
                },
                "{setting:?}"
            );
        }
    }

    /// The decision, on any machine: a missing pick falls back when there is
    /// something to fall back to and is reported; with nothing, the pick
    /// stays so the render fails naming it.
    #[test]
    fn a_missing_pick_falls_back_and_is_reported_or_stays_when_there_is_no_fallback() {
        let setting = Some(GONE.to_string());
        let with = choose_with(&setting, "C:/bundled/ffmpeg.exe", true, &none_on_path);
        assert_eq!(with.path, "C:/bundled/ffmpeg.exe");
        assert_eq!(with.missing.as_deref(), Some(GONE));
        let without = choose_with(&setting, "ffmpeg", false, &none_on_path);
        assert_eq!(without.path, GONE);
        assert_eq!(without.missing.as_deref(), Some(GONE));
        let picked = Some(existing_file());
        assert_eq!(
            choose_with(&picked, "fb", true, &none_on_path),
            Choice {
                path: existing_file(),
                missing: None,
                ..Default::default()
            }
        );
    }

    /// The warning names the FFmpeg that runs, not the bare `ffmpeg`.
    #[test]
    fn a_fallback_to_the_path_names_the_file_found_there() {
        let found = |name: &str| (name == "ffmpeg").then(|| "C:/tools/ffmpeg.exe".to_string());
        let choice = choose_with(&Some(GONE.into()), "ffmpeg", true, &found);
        assert_eq!(choice.path, "ffmpeg");
        assert_eq!(choice.using.as_deref(), Some("C:/tools/ffmpeg.exe"));
    }

    #[test]
    fn a_one_word_name_is_looked_up_on_the_path() {
        let found = |name: &str| (name == "ffmpeg.exe").then(|| "C:/tools/ffmpeg.exe".to_string());
        let named = choose_with(&Some("ffmpeg.exe".into()), "fb", true, &found);
        assert_eq!(
            named,
            Choice {
                path: "C:/tools/ffmpeg.exe".into(),
                missing: None,
                ..Default::default()
            }
        );
        let other = choose_with(&Some("ffmpegx.exe".into()), "fb", true, &found);
        assert!(other.missing.is_some());
    }

    /// Render While Capturing starts a batch per clip: 300 Starts with one
    /// stale value say it once, a different value says it again, and fixing
    /// then breaking again says it again.
    #[test]
    fn a_stale_value_is_announced_once_however_many_starts() {
        let stale = |p: &str| Choice {
            path: "fb".into(),
            missing: Some(p.into()),
            ..Default::default()
        };
        let mut last = None;
        let said = (0..300)
            .filter(|_| should_announce(&mut last, &stale("A")))
            .count();
        assert_eq!(said, 1);
        assert!(should_announce(&mut last, &stale("B")), "a new value");
        let working = Choice {
            path: "x".into(),
            missing: None,
            ..Default::default()
        };
        assert!(!should_announce(&mut last, &working));
        assert!(should_announce(&mut last, &stale("B")), "broken again");
    }

    /// Start says a stale pick once however many batches start (one per clip
    /// under Render While Capturing), and a new value again.
    #[tokio::test]
    async fn start_says_a_stale_pick_once_across_many_starts() {
        let live = LiveFfmpegPath::default();
        live.saved(&Some(GONE.to_string()));
        let said = std::sync::atomic::AtomicUsize::new(0);
        let say = |_: &Choice| {
            said.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        for _ in 0..300 {
            live.clone()
                .start(&say, RenderConfig::default())
                .await
                .unwrap();
        }
        assert_eq!(said.load(std::sync::atomic::Ordering::SeqCst), 1);
        live.saved(&Some("Z:/other/ffmpeg.exe".to_string()));
        live.clone()
            .start(&say, RenderConfig::default())
            .await
            .unwrap();
        assert_eq!(said.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    /// A pick that goes missing mid-batch is said once, and when the FFmpeg
    /// that runs did not change there is no "changed" line to write.
    #[tokio::test]
    async fn a_pick_that_goes_missing_mid_batch_is_said_once() {
        let (live, mut config, mut follower) = started(Some(None), "ffmpeg");
        let said = std::sync::atomic::AtomicUsize::new(0);
        let say = |_: &Choice| {
            said.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        live.saved(&Some(GONE.to_string()));
        follower.apply_logged(&say, &mut config, true);
        follower.apply_logged(&say, &mut config, true);
        assert_eq!(said.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// The same, through the manager's own handle.
    #[test]
    fn the_live_handle_remembers_what_it_announced() {
        let live = LiveFfmpegPath::default();
        let choice = Choice {
            path: "fb".into(),
            missing: Some("A".into()),
            ..Default::default()
        };
        assert!(live.take_announce(&choice));
        assert!(!live.clone().take_announce(&choice));
    }

    /// A refresh and a recovered batch use the same rule: a stale setting is
    /// not a change since queueing.
    #[test]
    fn a_stale_setting_does_not_read_as_a_change_since_queueing() {
        let stale = Some(GONE.to_string());
        let queued = path_for_setting(&stale);
        let (_, config, _) = started(Some(stale), &queued);
        assert_eq!(config.ffmpeg_path, queued);
    }
}
