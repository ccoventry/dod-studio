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
//! would hold up the scheduler's loop and with it every other render. Cancel
//! doesn't wait for it either, and a slow "not there" is kept for a while, so
//! a long batch doesn't wait again and again for the same drive.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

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

/// The FFmpeg an async command runs for `picked`, Settings' path: `look`
/// ([`resolve_ffmpeg`]) on the blocking pool, since a drive or network address
/// that doesn't answer can hold it for some 20 seconds. Takes the path, not
/// the settings, so their lock is free by then.
pub(crate) async fn resolve_off_worker(
    picked: Option<String>,
    look: fn(Option<&String>) -> PathBuf,
) -> PathBuf {
    tokio::task::spawn_blocking(move || look(picked.as_ref()))
        .await
        // Only a look that panicked: what no pick runs.
        .unwrap_or_else(|_| PathBuf::from("ffmpeg"))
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

impl Choice {
    /// The FFmpeg that runs, for a log line: its file where that is known,
    /// not the bare `ffmpeg`.
    fn shown(&self) -> &str {
        self.using.as_deref().unwrap_or(&self.path)
    }
}

/// [`choose_with`] on this machine: the bundled or PATH FFmpeg as the
/// fallback, and the Windows PATH for a one-word name. Stats the disk and
/// walks PATH, so not from a lock or an async worker.
pub(crate) fn choose(setting: &Option<String>) -> Choice {
    let fallback = resolve_ffmpeg(None).to_string_lossy().into_owned();
    choose_with(setting, &fallback, &|name| {
        resolve_absolute(name).map(|p| p.to_string_lossy().into_owned())
    })
}

/// What renders run for the Settings value `setting`: nothing picked (or the
/// bare default `ffmpeg`, any case) is `fallback`; a picked file is used as
/// it is; a one-word name (`ffmpeg.exe`) is what `on_path` finds; a pick that
/// is not there falls back with `missing` set, or, when `fallback` is the
/// bare `ffmpeg` and `on_path` finds none, stays so the render fails naming
/// it. `on_path` is asked only when its answer is used: every render of a
/// batch comes through here, and PATH can name a drive that is slow to answer.
pub(crate) fn choose_with(
    setting: &Option<String>,
    fallback: &str,
    on_path: &dyn Fn(&str) -> Option<String>,
) -> Choice {
    let Some(picked) = picked(setting) else {
        return Choice {
            path: fallback.to_string(),
            missing: None,
            ..Default::default()
        };
    };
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
    let using = (fallback == "ffmpeg").then(|| on_path("ffmpeg")).flatten();
    let has_fallback = fallback != "ffmpeg" || using.is_some();
    Choice {
        path: if has_fallback { fallback } else { picked }.to_string(),
        missing: Some(picked.to_string()),
        using,
    }
}

/// The FFmpeg picked in Settings, `None` for none or the bare default
/// `ffmpeg`, any case.
fn picked(setting: &Option<String>) -> Option<&str> {
    let picked = setting.as_deref().map(str::trim).unwrap_or_default();
    (!picked.is_empty() && !picked.eq_ignore_ascii_case("ffmpeg")).then_some(picked)
}

/// The path a scan or a recovered batch queues its takes with: the picked
/// FFmpeg as it is written, else the one renders fall back to. It isn't
/// looked for: a network address that doesn't answer takes Windows some 16
/// seconds, and the list would wait for it. Start looks before anything
/// renders ([`LiveFfmpegPath::start`]).
pub(crate) fn path_for_setting(setting: &Option<String>) -> String {
    match picked(setting) {
        Some(picked) => picked.to_string(),
        None => resolve_ffmpeg(None).to_string_lossy().into_owned(),
    }
}

/// Whether `choice`, what `setting` runs now, is another FFmpeg than the takes
/// were `queued` with. A pick queued as written ([`path_for_setting`]) that is
/// still the setting isn't, whatever file the look found for it: a missing one
/// has a line of its own ([`announce_missing`]).
fn changed_since_queueing(setting: &Option<String>, queued: &str, choice: &Choice) -> bool {
    choice.path != queued && picked(setting) != Some(queued)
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
    let using = (choice.path != *picked).then(|| choice.shown());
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
        config: RenderConfig,
    ) -> (RenderConfig, FfmpegInUse, Option<Choice>) {
        self.start_with(config, choose)
    }

    /// [`start_blocking`](Self::start_blocking) with a stand-in for
    /// [`choose`] in the tests: what it finds is the machine's.
    fn start_with(
        &self,
        mut config: RenderConfig,
        choose: fn(&Option<String>) -> Choice,
    ) -> (RenderConfig, FfmpegInUse, Option<Choice>) {
        let mut slow = None;
        let mut changed = false;
        let choice = self.snapshot().map(|setting| {
            let started = Instant::now();
            let choice = choose(&setting);
            changed = changed_since_queueing(&setting, &config.ffmpeg_path, &choice);
            slow = SlowMiss::of(&setting, &choice, started.elapsed());
            choice
        });
        if let Some(slow) = &slow {
            slow.log();
        }
        if let Some(choice) = &choice {
            if changed {
                native::log_markdown(&crate::messages::render::ffmpeg_path_refreshed(
                    &config.ffmpeg_path,
                    choice.shown(),
                ));
            }
            config.ffmpeg_path = choice.path.clone();
        }
        let follower = FfmpegInUse {
            live: self.clone(),
            choose,
            last: Arc::new(Mutex::new(LastUsed {
                known: choice.clone(),
                path: config.ffmpeg_path.clone(),
                looks: 0,
                taken: 0,
                unsaid: None,
                slow,
            })),
        };
        (config, follower, choice)
    }
}

/// A look that takes this long met a drive that doesn't answer: a file that is
/// there, or a drive that is gone, answers well within it.
const SLOW_LOOK: Duration = Duration::from_secs(1);
/// How long the answer of a slow look stands. Without it about every second
/// render of a batch waited 20 seconds for a network address where nothing
/// answers (measured on #2485); a drive that comes back is used after this.
const KEEP_SLOW_MISS: Duration = Duration::from_secs(5 * 60);

/// A pick that a slow look found missing, with another FFmpeg to run: the
/// batch's next renders take its answer instead of waiting for the same drive.
#[derive(Clone)]
struct SlowMiss {
    setting: Option<String>,
    choice: Choice,
    took: Duration,
    until: Instant,
}

impl SlowMiss {
    /// What to keep of a look that took `took`: nothing of a quick one, of one
    /// that found its pick, or of one with no other FFmpeg, whose render fails.
    fn of(setting: &Option<String>, choice: &Choice, took: Duration) -> Option<Self> {
        let picked = choice.missing.as_ref()?;
        if took < SLOW_LOOK || *picked == choice.path {
            return None;
        }
        Some(Self {
            setting: setting.clone(),
            choice: choice.clone(),
            took,
            until: Instant::now() + KEEP_SLOW_MISS,
        })
    }

    /// Says in the activity log that the answer is kept.
    fn log(&self) {
        native::log_markdown(&crate::messages::render::ffmpeg_pick_slow(
            self.choice.missing.as_deref().unwrap_or_default(),
            self.took,
            KEEP_SLOW_MISS,
        ));
    }

    /// Whether this is worth a log line after `kept`: not while that one
    /// stands for the same pick, as when renders waited side by side.
    fn is_news_after(&self, kept: Option<&Self>) -> bool {
        kept.is_none_or(|kept| kept.answer(&self.setting).is_none())
    }

    /// The kept answer, while it stands and is about `setting`.
    fn answer(&self, setting: &Option<String>) -> Option<Choice> {
        (self.setting == *setting && Instant::now() < self.until).then(|| self.choice.clone())
    }
}

/// What a batch's renders ran last, so that a change is said once.
struct LastUsed {
    /// The choice last taken, so a pick that goes missing is a change even
    /// when the FFmpeg that runs is the same.
    known: Option<Choice>,
    path: String,
    /// How many looks have started, and which of them `known` and `path` come
    /// from: one that started earlier and ends later doesn't replace them.
    looks: u64,
    taken: u64,
    /// A change found and not said yet: the render that found it was cancelled
    /// before it could, so the next one says it.
    unsaid: Option<Change>,
    slow: Option<SlowMiss>,
}

/// An FFmpeg change a render took.
struct Change {
    old: Choice,
    now: Choice,
}

impl Change {
    /// The activity log's line, when another FFmpeg runs than before.
    fn line(&self) -> Option<String> {
        (self.old.path != self.now.path).then(|| {
            crate::messages::render::ffmpeg_path_refreshed(self.old.shown(), self.now.shown())
        })
    }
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

/// How often a render waiting for its look at the disk checks its cancel
/// flag, as a running FFmpeg's does (`ffmpeg_run`).
const CANCEL_POLL: Duration = Duration::from_millis(200);

/// Returns once `cancel` is set.
async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

impl FfmpegInUse {
    /// [`apply_logged`](Self::apply_logged) saying a missing pick as the app does.
    #[must_use]
    pub async fn apply_for(
        &self,
        app: &AppHandle,
        cancel: &AtomicBool,
        config: &mut RenderConfig,
    ) -> bool {
        self.apply_logged(&|c| announce_missing(app, c), cancel, config)
            .await
    }

    /// Puts the FFmpeg there is now into `config`, the config of a render
    /// about to start, once the disk has been looked at. The batch's first
    /// render to find a change logs it, with the new FFmpeg's version line (as
    /// a batch's start does, #1492), and says a missing pick. A Skip render
    /// runs no FFmpeg, so nothing is looked at for it. False when `cancel` was
    /// set first: the look is left to end by itself, and the render must not
    /// start.
    #[must_use]
    pub async fn apply_logged(
        &self,
        say: &(dyn Fn(&Choice) + Sync),
        cancel: &AtomicBool,
        config: &mut RenderConfig,
    ) -> bool {
        if config.target_codec == RenderCodec::SourceCopy {
            return true;
        }
        let batch = self.clone();
        let look = tokio::task::spawn_blocking(move || batch.look());
        let found = tokio::select! {
            found = look => found,
            () = cancelled(cancel) => return false,
        };
        // Only a panic in the look ends the task without an answer; the render
        // then runs the FFmpeg the batch ran last.
        config.ffmpeg_path = found.unwrap_or_else(|_| lock_or_recover(&self.last).path.clone());
        let Some(change) = lock_or_recover(&self.last).unsaid.take() else {
            return true;
        };
        if self.live.take_announce(&change.now) {
            say(&change.now);
        }
        if let Some(line) = change.line() {
            native::log_markdown(&line);
            let now = change.now.path;
            let resumable = config.resumable_renders;
            tokio::task::spawn_blocking(move || {
                native::log_markdown(&native::hlcr::renderer::render_batch_start_line(
                    &now, resumable,
                ));
            });
        }
        true
    }

    /// Works out the FFmpeg for the setting as it is now, with no lock held,
    /// and takes it as the batch's, with a change left in `unsaid`. Returns
    /// the path to run: its own answer, or that of a look that started later
    /// and is done already. Stats the disk, so on the blocking pool only.
    fn look(&self) -> String {
        let (number, now, slow) = loop {
            let setting = self.live.snapshot();
            let mut last = lock_or_recover(&self.last);
            // Settings not read yet: the path the batch was queued with.
            let Some(setting) = setting else {
                return last.path.clone();
            };
            if let Some(kept) = last.slow.as_ref().and_then(|slow| slow.answer(&setting)) {
                return kept.path;
            }
            last.looks += 1;
            let number = last.looks;
            drop(last);
            let started = Instant::now();
            let now = (self.choose)(&setting);
            let slow = SlowMiss::of(&setting, &now, started.elapsed());
            // Saved again during a slow look: its answer is out of date.
            if self.live.snapshot().as_ref() == Some(&setting) {
                break (number, now, slow);
            }
        };
        let mut last = lock_or_recover(&self.last);
        if number < last.taken {
            return last.path.clone();
        }
        last.taken = number;
        // A quick look that finds the same doesn't end a kept answer: Windows
        // answers at once for a while after a drive has failed to.
        let news = slow
            .clone()
            .filter(|slow| slow.is_news_after(last.slow.as_ref()));
        if slow.is_some() || last.slow.as_ref().is_some_and(|kept| kept.choice != now) {
            last.slow = slow;
        }
        // Before Settings were read only the queued path is known.
        let before = last.known.replace(now.clone());
        let differs = match &before {
            Some(before) => *before != now,
            None => now.path != last.path,
        };
        if differs {
            let queued = std::mem::replace(&mut last.path, now.path.clone());
            let before = before.unwrap_or_else(|| Choice {
                path: queued,
                ..Default::default()
            });
            // From the FFmpeg last said, when a cancelled render left one unsaid.
            let old = last.unsaid.take().map_or(before, |unsaid| unsaid.old);
            last.unsaid = Some(Change {
                old,
                now: now.clone(),
            });
        }
        drop(last);
        if let Some(slow) = news {
            slow.log();
        }
        now.path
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
        let never = AtomicBool::new(false);
        assert!(batch.apply_logged(&say, &never, &mut config).await);
        config.ffmpeg_path
    }

    /// The change `batch`'s next look leaves to be said.
    fn next_change(batch: &FfmpegInUse) -> Option<Change> {
        batch.look();
        lock_or_recover(&batch.last).unsaid.take()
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
        assert!(next_change(&batch).is_none());
        live.saved(&Some(existing_file()));
        let change = next_change(&batch).expect("a change");
        assert_eq!(change.now.path, existing_file());
        assert_eq!(lock_or_recover(&batch.last).path, existing_file());
        assert!(next_change(&batch).is_none(), "taken once");
    }

    /// Start read "no override"; before the first render the user saves a path
    /// with a typo. The FFmpeg that runs is the same, but the pick is
    /// reported.
    #[test]
    fn a_pick_that_goes_missing_after_start_is_reported_though_the_ffmpeg_is_the_same() {
        let (live, _, batch) = started(Some(None), "ffmpeg");
        live.saved(&Some(GONE.to_string()));
        let change = next_change(&batch).expect("a change");
        assert_eq!(change.now.missing.as_deref(), Some(GONE));
    }

    /// A batch started on a picked file in `dir`, on a PC whose other FFmpeg
    /// is `C:/bundled/ffmpeg.exe`.
    fn started_on_a_file_in(dir: &Path) -> (PathBuf, FfmpegInUse) {
        let file = dir.join("ffmpeg.exe");
        std::fs::write(&file, b"").unwrap();
        let picked = file.to_string_lossy().into_owned();
        let (_, _, mut batch) = started(Some(Some(picked)), "ffmpeg");
        batch.choose = |s| choose_with(s, "C:/bundled/ffmpeg.exe", &none_on_path);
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
        batch.choose = |s| choose_with(s, "ffmpeg", &none_on_path);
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
        let never = AtomicBool::new(false);
        let say = |_: &Choice| panic!("said something");
        assert!(batch.apply_logged(&say, &never, &mut config).await);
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
        assert_eq!(next_change(&batch).expect("a change").now.path, "new");
    }

    /// Cancel while a drive is slow to answer: the render is told at once not
    /// to start, and what its look finds is said by the next one.
    #[tokio::test]
    async fn cancel_does_not_wait_for_a_slow_look() {
        static ANSWER: AtomicBool = AtomicBool::new(false);
        let (_, _, mut batch) = started(Some(Some(existing_file())), "ffmpeg");
        batch.choose = |setting| {
            while !ANSWER.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            choose_with(
                &setting.as_ref().map(|_| GONE.to_string()),
                "C:/bundled/ffmpeg.exe",
                &none_on_path,
            )
        };
        let mut config = RenderConfig::default();
        let cancel = AtomicBool::new(true);
        let say = |_: &Choice| panic!("a render that doesn't start said something");
        assert!(!batch.apply_logged(&say, &cancel, &mut config).await);
        ANSWER.store(true, Ordering::Relaxed);
        while lock_or_recover(&batch.last).unsaid.is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let said = AtomicUsize::new(0);
        assert_eq!(next_render(&batch, &said).await, "C:/bundled/ffmpeg.exe");
        assert_eq!(said.load(Ordering::SeqCst), 1);
    }

    /// Two changes found by renders that were cancelled before they could say
    /// one: what is left to say goes from the path last said to the newest.
    #[test]
    fn changes_nobody_said_are_said_as_one() {
        let (live, config, batch) = started(Some(Some(existing_file())), "ffmpeg");
        for name in ["first", "second"] {
            let dir = crate::test_support::Scratch::new(format!("ffmpeg_{name}_change"));
            let file = dir.path().join("ffmpeg.exe");
            std::fs::write(&file, b"").unwrap();
            live.saved(&Some(file.to_string_lossy().into_owned()));
            batch.look();
        }
        let change = lock_or_recover(&batch.last).unsaid.take().expect("one");
        assert_eq!(change.old.path, config.ffmpeg_path);
        assert!(change.now.path.contains("ffmpeg_second_change"));
    }

    /// A look that saw the file just before it went, and ends after another
    /// render's look: that render's answer stands and is used.
    #[test]
    fn an_older_look_that_ends_last_does_not_replace_a_newer_answer() {
        static NEWER: std::sync::OnceLock<FfmpegInUse> = std::sync::OnceLock::new();
        let (_, _, mut batch) = started(Some(Some(existing_file())), "ffmpeg");
        let mut newer = batch.clone();
        newer.choose = |_| Choice {
            path: "C:/bundled/ffmpeg.exe".to_string(),
            missing: Some(existing_file()),
            ..Default::default()
        };
        NEWER.set(newer).ok().unwrap();
        batch.choose = |setting| {
            let seen = choose(setting);
            NEWER.get().unwrap().look();
            seen
        };
        assert_eq!(batch.look(), "C:/bundled/ffmpeg.exe");
        let change = lock_or_recover(&batch.last).unsaid.take().expect("one");
        assert_eq!(change.now.missing, Some(existing_file()));
        assert_eq!(lock_or_recover(&batch.last).path, "C:/bundled/ffmpeg.exe");
    }

    /// A drive that takes its time to say "not there" is asked once, by the
    /// first render; the ones after it take that answer, and it is said once.
    #[tokio::test]
    async fn a_slow_miss_is_not_waited_for_again() {
        static LOOKS: AtomicUsize = AtomicUsize::new(0);
        let (_, _, mut batch) = started(Some(Some(existing_file())), "ffmpeg");
        batch.choose = |_| {
            LOOKS.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(SLOW_LOOK);
            choose_with(&Some(GONE.into()), "C:/bundled/ffmpeg.exe", &none_on_path)
        };
        let said = AtomicUsize::new(0);
        for _ in 0..4 {
            assert_eq!(next_render(&batch, &said).await, "C:/bundled/ffmpeg.exe");
        }
        assert_eq!(LOOKS.load(Ordering::SeqCst), 1);
        assert_eq!(said.load(Ordering::SeqCst), 1);
    }

    /// Start waits for the drive once; its renders don't wait again.
    #[test]
    fn a_slow_miss_at_start_is_kept_for_the_batchs_renders() {
        static LOOKS: AtomicUsize = AtomicUsize::new(0);
        let live = LiveFfmpegPath::default();
        live.saved(&Some(GONE.to_string()));
        let (_, batch, _) = live.start_with(RenderConfig::default(), |setting| {
            LOOKS.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(SLOW_LOOK);
            choose_with(setting, "C:/bundled/ffmpeg.exe", &none_on_path)
        });
        assert_eq!(batch.look(), "C:/bundled/ffmpeg.exe");
        assert_eq!(LOOKS.load(Ordering::SeqCst), 1);
    }

    /// Two renders wait for the same drive and a third gets a quick answer
    /// beside them: it stays kept, and it is news once; another dead address
    /// is news again.
    #[test]
    fn a_kept_miss_is_news_once_and_a_quick_look_does_not_end_it() {
        let setting = Some(GONE.to_string());
        let miss = choose_with(&setting, "C:/bundled/ffmpeg.exe", &none_on_path);
        let kept = SlowMiss::of(&setting, &miss, SLOW_LOOK).unwrap();
        assert!(kept.is_news_after(None));
        assert!(!kept.is_news_after(Some(&kept)));
        let over = SlowMiss {
            until: Instant::now(),
            ..kept.clone()
        };
        assert!(kept.is_news_after(Some(&over)));
        let other = Some("Z:/another/ffmpeg.exe".to_string());
        let miss = choose_with(&other, "C:/bundled/ffmpeg.exe", &none_on_path);
        let another = SlowMiss::of(&other, &miss, SLOW_LOOK).unwrap();
        assert!(another.is_news_after(Some(&kept)));

        // The slow look ends while a quick one runs.
        static BATCH: std::sync::OnceLock<FfmpegInUse> = std::sync::OnceLock::new();
        let (_, _, mut batch) = started(Some(setting), "ffmpeg");
        BATCH.set(batch.clone()).ok().unwrap();
        lock_or_recover(&batch.last).slow = None;
        batch.choose = |setting| {
            let choice = choose_with(setting, "C:/bundled/ffmpeg.exe", &none_on_path);
            lock_or_recover(&BATCH.get().unwrap().last).slow =
                SlowMiss::of(setting, &choice, SLOW_LOOK);
            choice
        };
        batch.look();
        assert!(lock_or_recover(&batch.last).slow.is_some());
    }

    /// Only a slow miss with another FFmpeg to run is kept: not a quick one,
    /// not a pick that was found, not one whose renders fail anyway.
    #[test]
    fn only_a_slow_miss_with_another_ffmpeg_is_kept() {
        let setting = Some(GONE.to_string());
        let miss = choose_with(&setting, "C:/bundled/ffmpeg.exe", &none_on_path);
        let quick = SLOW_LOOK - Duration::from_millis(1);
        assert!(SlowMiss::of(&setting, &miss, SLOW_LOOK).is_some());
        assert!(SlowMiss::of(&setting, &miss, quick).is_none());
        let no_other = choose_with(&setting, "ffmpeg", &none_on_path);
        assert!(SlowMiss::of(&setting, &no_other, SLOW_LOOK).is_none());
        let picked = Some(existing_file());
        let found = choose_with(&picked, "C:/bundled/ffmpeg.exe", &none_on_path);
        assert!(SlowMiss::of(&picked, &found, SLOW_LOOK).is_none());
    }

    /// A kept answer ends with its time, so a drive that is back is used
    /// again, and with another pick in Settings.
    #[test]
    fn a_kept_miss_ends_with_its_time_or_another_pick() {
        let setting = Some(GONE.to_string());
        let miss = choose_with(&setting, "C:/bundled/ffmpeg.exe", &none_on_path);
        let (live, _, batch) = started(Some(setting.clone()), "ffmpeg");
        let keep = |until| {
            let kept = SlowMiss {
                until,
                ..SlowMiss::of(&setting, &miss, SLOW_LOOK).unwrap()
            };
            lock_or_recover(&batch.last).slow = Some(kept);
        };
        let looks = || lock_or_recover(&batch.last).looks;
        keep(Instant::now() + KEEP_SLOW_MISS);
        assert_eq!(batch.look(), "C:/bundled/ffmpeg.exe");
        assert_eq!(looks(), 0, "the kept answer");
        live.saved(&Some(existing_file()));
        assert_eq!(batch.look(), existing_file());
        assert_eq!(looks(), 1, "another pick");
        live.saved(&setting);
        keep(Instant::now());
        batch.look();
        assert_eq!(looks(), 2, "its time is over");
    }

    /// The log names the file that runs, not the bare `ffmpeg`.
    #[test]
    fn a_choice_is_shown_by_its_file_where_that_is_known() {
        let found = |name: &str| (name == "ffmpeg").then(|| "C:/tools/ffmpeg.exe".to_string());
        let fallback = choose_with(&Some(GONE.into()), "ffmpeg", &found);
        assert_eq!(fallback.shown(), "C:/tools/ffmpeg.exe");
        assert_eq!(choose_with(&None, "ffmpeg", &found).shown(), "ffmpeg");
        let picked = choose_with(&Some(existing_file()), "ffmpeg", &found);
        let back = Change {
            old: fallback.clone(),
            now: picked.clone(),
        };
        let line = back.line().expect("another FFmpeg");
        assert!(line.contains("C:/tools/ffmpeg.exe") && line.contains(&existing_file()));
        let same = Change {
            old: picked.clone(),
            now: picked,
        };
        assert!(same.line().is_none());
    }

    /// Every render asks, so PATH is not walked for an answer nothing uses.
    #[test]
    fn path_is_not_searched_when_the_pick_is_there_or_nothing_is_picked() {
        let searched = |_: &str| -> Option<String> { panic!("searched PATH") };
        let picked = choose_with(&Some(existing_file()), "ffmpeg", &searched);
        assert_eq!(picked.path, existing_file());
        assert_eq!(choose_with(&None, "ffmpeg", &searched).path, "ffmpeg");
        let bundled = choose_with(&Some(GONE.into()), "C:/bundled/ffmpeg.exe", &searched);
        assert_eq!(bundled.path, "C:/bundled/ffmpeg.exe");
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
                choose_with(&setting, "fb", &none_on_path),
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
        let with = choose_with(&setting, "C:/bundled/ffmpeg.exe", &none_on_path);
        assert_eq!(with.path, "C:/bundled/ffmpeg.exe");
        assert_eq!(with.missing.as_deref(), Some(GONE));
        let without = choose_with(&setting, "ffmpeg", &none_on_path);
        assert_eq!(without.path, GONE);
        assert_eq!(without.missing.as_deref(), Some(GONE));
        let picked = Some(existing_file());
        assert_eq!(
            choose_with(&picked, "fb", &none_on_path),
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
        let choice = choose_with(&Some(GONE.into()), "ffmpeg", &found);
        assert_eq!(choice.path, "ffmpeg");
        assert_eq!(choice.using.as_deref(), Some("C:/tools/ffmpeg.exe"));
    }

    #[test]
    fn a_one_word_name_is_looked_up_on_the_path() {
        let found = |name: &str| (name == "ffmpeg.exe").then(|| "C:/tools/ffmpeg.exe".to_string());
        let named = choose_with(&Some("ffmpeg.exe".into()), "fb", &found);
        assert_eq!(
            named,
            Choice {
                path: "C:/tools/ffmpeg.exe".into(),
                missing: None,
                ..Default::default()
            }
        );
        let other = choose_with(&Some("ffmpegx.exe".into()), "fb", &found);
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

    /// The takes are queued with the pick as Settings has it, there or not:
    /// looking for one on a network address that doesn't answer held back Scan
    /// for Takes' list for 16 seconds.
    #[test]
    fn a_scan_queues_the_pick_as_written_and_start_looks_for_it() {
        let typed = Some(format!(" {GONE} "));
        assert_eq!(path_for_setting(&typed), GONE);
        // A name PATH has here: looked for, it would come back as a full path.
        let on_path = format!("cargo{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(path_for_setting(&Some(on_path.clone())), on_path);
        let fallback = path_for_setting(&None);
        assert_eq!(path_for_setting(&Some("FFmpeg".into())), fallback);
        let live = LiveFfmpegPath::default();
        live.saved(&typed);
        let queued = RenderConfig {
            ffmpeg_path: path_for_setting(&typed),
            ..RenderConfig::default()
        };
        let (config, _, _) = live.start_with(queued, |setting| {
            choose_with(setting, "C:/bundled/ffmpeg.exe", &none_on_path)
        });
        assert_eq!(config.ffmpeg_path, "C:/bundled/ffmpeg.exe");
    }

    /// Only another setting is a change since queueing, not the file a look
    /// finds for the same one.
    #[test]
    fn a_stale_setting_does_not_read_as_a_change_since_queueing() {
        let bundled = "C:/bundled/ffmpeg.exe";
        let on_path = |name: &str| Some(format!("C:/tools/{name}"));
        for picked in [GONE, "ffmpeg.exe", " ffmpeg.exe ", "ffmpeg", ""] {
            let setting = Some(picked.to_string());
            let queued = match super::picked(&setting) {
                Some(_) => path_for_setting(&setting),
                None => bundled.to_string(),
            };
            let choice = choose_with(&setting, bundled, &on_path);
            assert!(
                !changed_since_queueing(&setting, &queued, &choice),
                "{picked:?}"
            );
        }
        let setting = Some(existing_file());
        let choice = choose_with(&setting, bundled, &on_path);
        assert!(changed_since_queueing(&setting, GONE, &choice));
        assert!(changed_since_queueing(&setting, bundled, &choice));
        let none = choose_with(&None, bundled, &on_path);
        assert!(changed_since_queueing(&None, GONE, &none));
    }
}
