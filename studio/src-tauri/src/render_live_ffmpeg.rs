//! Configuration > Paths' FFmpeg as Settings has it now (#1658). A render
//! batch used to keep the FFmpeg path resolved when its takes were queued, so
//! Retry and Reset kept failing "FFmpeg not found" after the user fixed the
//! setting, until Clear Queue and a rescan. Start reads it again, and so does
//! each render as it starts, which also looks whether the file is still there
//! (#2455: its drive can go away while a batch runs). A picked path whose
//! file is gone is not an error when another FFmpeg exists (the bundled one,
//! then the Windows PATH): renders use it, and the activity log and one toast
//! per batch say so. Only with no other FFmpeg do renders fail, naming the
//! picked path.
//!
//! Every look at the disk is on the blocking pool, and a render's own is in
//! that render's task: a drive that doesn't answer can take 20 seconds, which
//! would hold up the scheduler's loop and with it every other render.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
use native::hlcr::config::{RenderCodec, RenderConfig};
use native::shared::hlae_ffmpeg::{bare_name_found, resolve_absolute};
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
/// a file), where starting it looks: Studio's own folder `studio_dir`, then
/// PATH (`hlae_ffmpeg::bare_name_found`).
fn can_start(path: &str, studio_dir: Option<&Path>) -> bool {
    if path != "ffmpeg" {
        return Path::new(path).is_file();
    }
    bare_name_found(path, studio_dir).is_some()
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

/// What Settings saved last, and what was last announced as missing. The
/// setting is `None` until Settings load, when the path a batch was queued
/// with stands; `Some(None)` is "no override".
#[derive(Clone, Default)]
pub(crate) struct LiveFfmpegPath {
    setting: Arc<RwLock<Option<Option<String>>>>,
    announced: Arc<Mutex<Option<Choice>>>,
}

impl LiveFfmpegPath {
    /// Settings were loaded or saved with `setting`. Returns whether that
    /// changed it, for the activity log.
    pub fn saved(&self, setting: &Option<String>) -> bool {
        let before = write_or_recover(&self.setting).replace(setting.clone());
        before.is_some_and(|old| old != *setting)
    }

    /// Cloned out so no lock is held while the path is worked out.
    fn snapshot(&self) -> Option<Option<String>> {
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
        let choice = self.snapshot().map(|setting| choose(&setting));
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
            choose,
            last: Arc::new(Mutex::new(LastUsed {
                known: choice.clone(),
                path: config.ffmpeg_path.clone(),
            })),
        };
        (config, follower, choice)
    }
}

/// What a batch's renders ran last, so that a change is said once.
struct LastUsed {
    /// The choice last taken, so a pick that goes missing is a change even
    /// when the FFmpeg that runs is the same.
    known: Option<Choice>,
    path: String,
}

/// An FFmpeg change a render took.
struct Change {
    old: String,
    now: Choice,
}

/// The FFmpeg one render batch runs, following [`LiveFfmpegPath`] and the
/// disk. Every render of the batch has a clone and asks it as it starts.
#[derive(Clone)]
pub(crate) struct FfmpegInUse {
    live: LiveFfmpegPath,
    /// [`choose`], which the tests replace: what it finds is the machine's.
    choose: fn(&Option<String>) -> Choice,
    last: Arc<Mutex<LastUsed>>,
}

impl FfmpegInUse {
    /// [`apply_logged`](Self::apply_logged) saying a missing pick as the app does.
    pub async fn apply_for(&self, app: &AppHandle, config: &mut RenderConfig) {
        self.apply_logged(&|c| announce_missing(app, c), config)
            .await;
    }

    /// Puts the FFmpeg there is now into `config`, the config of a render
    /// about to start, once the disk has been looked at. The batch's first
    /// render to find a change logs it, with the new FFmpeg's version line (as
    /// a batch's start does, #1492), and says a missing pick. A Skip render
    /// runs no FFmpeg, so nothing is looked at for it.
    pub async fn apply_logged(&self, say: &(dyn Fn(&Choice) + Sync), config: &mut RenderConfig) {
        if config.target_codec == RenderCodec::SourceCopy {
            return;
        }
        let batch = self.clone();
        // Only a panic in the look ends the task without an answer; the render
        // then runs the FFmpeg the batch ran last.
        let change = tokio::task::spawn_blocking(move || batch.look())
            .await
            .unwrap_or(None);
        config.ffmpeg_path = lock_or_recover(&self.last).path.clone();
        let Some(change) = change else {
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
            let resumable = config.resumable_renders;
            tokio::task::spawn_blocking(move || {
                native::log_markdown(&native::hlcr::renderer::render_batch_start_line(
                    &now, resumable,
                ));
            });
        }
    }

    /// Works out the FFmpeg for the setting as it is now, with no lock held,
    /// and takes it as the batch's. Returns the change when there is one.
    /// Stats the disk, so on the blocking pool only.
    fn look(&self) -> Option<Change> {
        let mut setting = self.live.snapshot()?;
        let now = loop {
            let now = (self.choose)(&setting);
            // Saved again during a slow look: its answer is out of date, and
            // another render may have taken the newer one already.
            let latest = self.live.snapshot()?;
            if latest == setting {
                break now;
            }
            setting = latest;
        };
        let mut last = lock_or_recover(&self.last);
        let differs = match last.known.replace(now.clone()) {
            Some(before) => before != now,
            None => now.path != last.path,
        };
        if !differs {
            return None;
        }
        let old = std::mem::replace(&mut last.path, now.path.clone());
        Some(Change { old, now })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    /// The path the batch's next render runs, with every missing pick said
    /// counted in `said`.
    async fn next_render(batch: &FfmpegInUse, said: &AtomicUsize) -> String {
        let mut config = RenderConfig::default();
        let say = |_: &Choice| {
            said.fetch_add(1, Ordering::SeqCst);
        };
        batch.apply_logged(&say, &mut config).await;
        config.ffmpeg_path
    }

    #[tokio::test]
    async fn the_queued_path_stands_until_settings_are_read() {
        let (_, config, batch) = started(None, "queued.exe");
        assert_eq!(config.ffmpeg_path, "queued.exe");
        let said = AtomicUsize::new(0);
        assert_eq!(next_render(&batch, &said).await, "queued.exe");
        assert_eq!(said.load(Ordering::SeqCst), 0);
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
    /// for the renders a running batch starts next (#1658).
    #[test]
    fn a_path_picked_after_queueing_reaches_the_next_render_and_is_one_change() {
        let (live, _, batch) = started(Some(None), "ffmpeg");
        assert!(batch.look().is_none());
        live.saved(&Some(existing_file()));
        let change = batch.look().expect("a change");
        assert_eq!(change.now.path, existing_file());
        assert_eq!(lock_or_recover(&batch.last).path, existing_file());
        assert!(batch.look().is_none(), "taken once");
    }

    /// Start read "no override"; before the first render the user saves a path
    /// with a typo. The FFmpeg that runs is the same, but the pick is
    /// reported.
    #[test]
    fn a_pick_that_goes_missing_after_start_is_reported_though_the_ffmpeg_is_the_same() {
        let (live, _, batch) = started(Some(None), "ffmpeg");
        live.saved(&Some(GONE.to_string()));
        let change = batch.look().expect("a change");
        assert_eq!(change.now.missing.as_deref(), Some(GONE));
    }

    /// A batch started on a picked file in `dir`, on a PC whose other FFmpeg
    /// is `C:/bundled/ffmpeg.exe`.
    fn started_on_a_file_in(dir: &Path) -> (PathBuf, FfmpegInUse) {
        let file = dir.join("ffmpeg.exe");
        std::fs::write(&file, b"").unwrap();
        let picked = file.to_string_lossy().into_owned();
        let (_, _, mut batch) = started(Some(Some(picked)), "ffmpeg");
        batch.choose = |s| choose_with(s, "C:/bundled/ffmpeg.exe", true, &none_on_path);
        (file, batch)
    }

    /// #2455: the picked file goes away while a batch runs and the setting
    /// stays the same. The renders that start later run the other FFmpeg, with
    /// one warning for all of them.
    #[tokio::test]
    async fn renders_started_after_the_picked_file_goes_run_the_other_ffmpeg() {
        let dir = crate::test_support::Scratch::new("ffmpeg_goes_mid_batch");
        let (file, batch) = started_on_a_file_in(dir.path());
        let said = AtomicUsize::new(0);
        assert_eq!(next_render(&batch, &said).await, file.to_string_lossy());
        std::fs::remove_file(&file).unwrap();
        // Two at once, as two render slots start them, and one later.
        let both = tokio::join!(next_render(&batch, &said), next_render(&batch, &said));
        let later = next_render(&batch, &said).await;
        for path in [both.0, both.1, later] {
            assert_eq!(path, "C:/bundled/ffmpeg.exe");
        }
        assert_eq!(said.load(Ordering::SeqCst), 1);
    }

    /// The drive comes back: the picked file is used again, and going away a
    /// second time is said again.
    #[tokio::test]
    async fn the_picked_file_is_used_again_once_it_is_back() {
        let dir = crate::test_support::Scratch::new("ffmpeg_comes_back");
        let (file, batch) = started_on_a_file_in(dir.path());
        let said = AtomicUsize::new(0);
        std::fs::remove_file(&file).unwrap();
        next_render(&batch, &said).await;
        std::fs::write(&file, b"").unwrap();
        assert_eq!(next_render(&batch, &said).await, file.to_string_lossy());
        assert_eq!(said.load(Ordering::SeqCst), 1);
        std::fs::remove_file(&file).unwrap();
        next_render(&batch, &said).await;
        assert_eq!(said.load(Ordering::SeqCst), 2);
    }

    /// With no other FFmpeg the render keeps the picked path, so it fails
    /// naming it.
    #[tokio::test]
    async fn a_picked_file_that_goes_with_no_other_ffmpeg_stays_the_renders_path() {
        let dir = crate::test_support::Scratch::new("ffmpeg_goes_no_other");
        let (file, mut batch) = started_on_a_file_in(dir.path());
        batch.choose = |s| choose_with(s, "ffmpeg", false, &none_on_path);
        std::fs::remove_file(&file).unwrap();
        let said = AtomicUsize::new(0);
        assert_eq!(next_render(&batch, &said).await, file.to_string_lossy());
        assert_eq!(said.load(Ordering::SeqCst), 1);
    }

    /// A Skip render copies its file: no look at the disk, and no warning
    /// about an FFmpeg it doesn't run.
    #[tokio::test]
    async fn a_skip_render_looks_for_no_ffmpeg() {
        let (_, _, mut batch) = started(Some(Some(GONE.to_string())), "ffmpeg");
        batch.choose = |_| panic!("looked at the disk");
        let mut config = RenderConfig {
            target_codec: RenderCodec::SourceCopy,
            ffmpeg_path: "as queued".to_string(),
            ..RenderConfig::default()
        };
        batch
            .apply_logged(&|_| panic!("said something"), &mut config)
            .await;
        assert_eq!(config.ffmpeg_path, "as queued");
    }

    /// The setting is saved again while a render looks at a drive that is
    /// slow to answer: the render runs what the setting says now.
    #[test]
    fn a_save_during_a_slow_look_is_looked_at_too() {
        static LIVE: std::sync::OnceLock<LiveFfmpegPath> = std::sync::OnceLock::new();
        let (live, _, mut batch) = started(Some(None), "ffmpeg");
        LIVE.set(live.clone()).ok().unwrap();
        live.saved(&Some("slow".to_string()));
        batch.choose = |setting| {
            if setting.as_deref() == Some("slow") {
                LIVE.get().unwrap().saved(&Some("new".to_string()));
            }
            Choice {
                path: setting.clone().unwrap_or_default(),
                ..Default::default()
            }
        };
        assert_eq!(batch.look().expect("a change").now.path, "new");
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
        let said = AtomicUsize::new(0);
        let say = |_: &Choice| {
            said.fetch_add(1, Ordering::SeqCst);
        };
        for _ in 0..300 {
            live.clone()
                .start(&say, RenderConfig::default())
                .await
                .unwrap();
        }
        assert_eq!(said.load(Ordering::SeqCst), 1);
        live.saved(&Some("Z:/other/ffmpeg.exe".to_string()));
        live.clone()
            .start(&say, RenderConfig::default())
            .await
            .unwrap();
        assert_eq!(said.load(Ordering::SeqCst), 2);
    }

    /// A setting saved mid-batch that names no file is said once, though the
    /// FFmpeg that runs did not change.
    #[tokio::test]
    async fn a_pick_that_goes_missing_mid_batch_is_said_once() {
        let (live, _, batch) = started(Some(None), "ffmpeg");
        let said = AtomicUsize::new(0);
        live.saved(&Some(GONE.to_string()));
        next_render(&batch, &said).await;
        next_render(&batch, &said).await;
        assert_eq!(said.load(Ordering::SeqCst), 1);
    }

    /// Once per batch and choice, through the manager's own handle.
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
