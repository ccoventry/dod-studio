use crate::download_progress::DownloadMeter;
use lock_recover::lock_or_recover;
use semver::Version;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Fixed manifest URLs — one GitHub Release per channel. `stable` is
/// published to the repo's `/releases/latest` alias (release_stable.yml,
/// cut from `main`); `experimental` is republished in place under a fixed
/// `experimental-latest` prerelease tag (release_experimental.yml, cut on
/// demand from `dev` or a release branch).
/// See issue #133 / docs/archive is not relevant here — this is new.
const STABLE_ENDPOINT: &str =
    "https://github.com/ccoventry/dod-studio/releases/latest/download/latest.json";
const EXPERIMENTAL_ENDPOINT: &str =
    "https://github.com/ccoventry/dod-studio/releases/download/experimental-latest/latest.json";

/// How long an update check or download waits on a silent connection before it
/// fails: the plugin sets no limit, so a connection that died without a word
/// left the window at "Downloading the update…", its button off, until Studio
/// was closed. Counted from the last data, so a slow download goes on.
const SILENCE_LIMIT: Duration = Duration::from_secs(30);

/// An update channel, parsed once from the IPC string the check is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Channel {
    Stable,
    Experimental,
}

impl Channel {
    fn parse(channel: &str) -> Result<Self, String> {
        match channel {
            "experimental" => Ok(Self::Experimental),
            "stable" => Ok(Self::Stable),
            other => Err(crate::messages::unknown_update_channel(other)),
        }
    }

    /// The channel's name as the settings and the activity log spell it.
    fn name(self) -> &'static str {
        match self {
            Self::Experimental => "experimental",
            Self::Stable => "stable",
        }
    }
}

fn endpoint_for_channel(channel: Channel) -> Result<url::Url, String> {
    let raw = match channel {
        Channel::Experimental => EXPERIMENTAL_ENDPOINT,
        Channel::Stable => STABLE_ENDPOINT,
    };
    url::Url::parse(raw).map_err(crate::messages::invalid_updater_endpoint_url)
}

/// What a check makes of the release a channel's manifest names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Offer {
    /// Offered as an update.
    Offered,
    /// The running version, so there is nothing to offer.
    UpToDate,
    /// Lower than the running version: refused, so an older signed release's
    /// manifest can't roll a user back (#2163).
    OlderRefused,
}

/// What `remote` is to the running `current`, checked on `channel`. Only a
/// higher version is offered (#2163), but for one way back: an experimental
/// build checking Stable gets the stable release, whose number is usually the
/// lower one. Experimental builds carry a `-<run number>` suffix
/// (release_experimental.yml) and stable ones never do (release_stable.yml
/// refuses a suffix), so the running build's own channel shows in its version.
fn update_offer(channel: Channel, current: &Version, remote: &Version) -> Offer {
    let back_to_stable = channel == Channel::Stable && !current.pre.is_empty();
    if remote == current {
        Offer::UpToDate
    } else if back_to_stable || remote > current {
        Offer::Offered
    } else {
        Offer::OlderRefused
    }
}

/// Whether the check takes `remote` as an update ([`update_offer`]).
fn is_offered(channel: Channel, current: &Version, remote: &Version) -> bool {
    let offer = update_offer(channel, current, remote);
    if offer == Offer::OlderRefused {
        // The check then reports "up to date"; this line keeps the refused
        // manifest, the sign of an attempted rollback.
        native::log_markdown(&crate::messages::update::older_update_refused(
            channel.name(),
            remote,
            current,
        ));
    }
    offer == Offer::Offered
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
}

/// Holds the `Update` handle a successful check produced, since it carries a
/// live download/signature-verify closure that can't cross the IPC boundary
/// — `download_update` and `install_update` read it back out.
#[derive(Default)]
pub struct UpdaterState {
    pub pending: Arc<Mutex<Option<Update>>>,
    /// The download and the install are two commands so the frontend can ask
    /// about unsaved work between them: on Windows the install closes Studio
    /// (#2206).
    downloaded: Mutex<Option<Downloaded<Update>>>,
    /// The checks begun so far. Only the newest may say what is pending: one
    /// of the channel picked before can end after it.
    checks: AtomicU64,
}

/// A downloaded installer with the update it is of. The install goes by this
/// pair, not by what is pending: a check that ends after the download can find
/// another version, or none.
#[derive(Clone)]
struct Downloaded<T> {
    version: String,
    update: T,
    bytes: Arc<[u8]>,
}

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: tauri::State<'_, UpdaterState>,
    channel: String,
) -> Result<Option<UpdateInfo>, String> {
    let channel = Channel::parse(&channel)?;
    let endpoint = endpoint_for_channel(channel)?;
    let check = begin_check(&state.checks);
    let quitting = app.clone();
    let updater = app
        .updater_builder()
        // On Windows the install unpacks the update, runs this, starts the
        // installer and quits: from here on a file opened from Explorer
        // opens in a new window rather than be lost with this copy (#2080).
        // This replaces the plugin's own hook, so it does that hook's cleanup
        // too, which hides the window. A failed download or unpack never gets
        // here; an installer that can't be started leaves Studio running
        // after it, and `undo_quit_for_install` puts both back.
        .on_before_exit(move || {
            crate::open_files::stop_taking_open_files();
            quitting.cleanup_before_exit();
        })
        .endpoints(vec![endpoint])
        .map_err(crate::messages::failed_to_set_updater_endpoint)?
        .configure_client(|client| {
            client
                .connect_timeout(SILENCE_LIMIT)
                .read_timeout(SILENCE_LIMIT)
        })
        // A debug build only reports what is published (`refuse_debug_build`),
        // whatever its own placeholder version is.
        .version_comparator(move |current, remote| {
            cfg!(debug_assertions) || is_offered(channel, &current, &remote.version)
        })
        .build()
        .map_err(crate::messages::failed_to_build_updater)?;

    let update = updater.check().await.map_err(|e| {
        native::log_markdown(&crate::messages::update::update_check_failed(
            channel.name(),
            &e,
        ));
        e.to_string()
    })?;
    native::log_markdown(&crate::messages::update::update_check_result(
        channel.name(),
        update
            .as_ref()
            .map(|u| (u.current_version.as_str(), u.version.as_str())),
    ));

    match update {
        Some(update) => {
            let info = UpdateInfo {
                version: update.version.clone(),
                current_version: update.current_version.clone(),
                notes: update.body.clone(),
                pub_date: update.date.map(|d| d.to_string()),
            };
            keep_if_newest(&state.pending, &state.checks, check, Some(update));
            Ok(Some(info))
        }
        None => {
            keep_if_newest(&state.pending, &state.checks, check, None);
            Ok(None)
        }
    }
}

/// The update a check found, left in place: a failed download re-enables
/// Download & Install (`updater_pane.js`), and a retry needs it still there.
/// Taking it out made every retry fail with "no update available".
fn pending_update<T: Clone>(slot: &Mutex<Option<T>>) -> Option<T> {
    lock_or_recover(slot).clone()
}

/// Counts a check as it begins. Returns its number.
fn begin_check(checks: &AtomicU64) -> u64 {
    checks.fetch_add(1, Ordering::SeqCst) + 1
}

/// Keeps what the check number `check` found as the pending update, unless a
/// later check has begun since.
fn keep_if_newest<T>(slot: &Mutex<Option<T>>, checks: &AtomicU64, check: u64, found: Option<T>) {
    let mut pending = lock_or_recover(slot);
    if checks.load(Ordering::SeqCst) == check {
        *pending = found;
    }
}

/// Refuses an install while another window of this Studio is open. The
/// installer closes every process of the file it replaces and asks nobody
/// (Tauri's `CheckIfAppIsRunning`, with the `/P` the updater passes), so that
/// window's unsaved project, its renders and its watch over a batch would go
/// without a word.
fn refuse_other_windows() -> Result<(), String> {
    match std::env::current_exe() {
        Ok(exe) => refuse_others(native::sys::process::others_running(&exe).len()),
        // Without the path no update could ever be installed if this refused.
        Err(e) => {
            native::log_markdown(&crate::messages::update::other_windows_unknown(e));
            Ok(())
        }
    }
}

fn refuse_others(others: usize) -> Result<(), String> {
    if others == 0 {
        return Ok(());
    }
    native::log_markdown(&crate::messages::update::other_windows_open_log(others));
    Err(crate::messages::update::other_windows_open(others))
}

/// Undoes what the install's `on_before_exit` hook did, for an install that
/// failed after it: Studio stays open, so its window shows again (the hook's
/// cleanup hid it) and then takes files from Explorer again (#2080). In that
/// order, so no file opens in a window nobody sees. Does nothing when the
/// install failed before the hook ran.
fn undo_quit_for_install(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main")
        && let Err(e) = window.show()
    {
        native::log_markdown(&crate::messages::update::window_not_shown_again(&e));
    }
    crate::open_files::take_open_files_again();
}

/// A debug build is a `tauri dev` session or a `--debug` bundle made from the
/// repo. Installing from it would quit it and replace the *installed* app, so
/// both commands refuse; the frontend never offers it either.
fn refuse_debug_build() -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err(crate::messages::LOCAL_BUILD_CANNOT_INSTALL_UPDATE.to_string());
    }
    Ok(())
}

/// Whether the download kept is of `version`: a check since may have found a
/// newer one, which needs its own.
fn is_downloaded<T>(slot: &Mutex<Option<Downloaded<T>>>, version: &str) -> bool {
    lock_or_recover(slot)
        .as_ref()
        .is_some_and(|held| held.version == version)
}

/// Downloads the update the last check found and keeps it for
/// `install_update`; a second call for the same version reuses it. Download,
/// then install, rather than `download_and_install`: its download-finished
/// callback fires before the signature check and the install, too early for
/// "Installing" or "Ready" (#957).
#[tauri::command]
pub async fn download_update(
    app: AppHandle,
    state: tauri::State<'_, UpdaterState>,
) -> Result<(), String> {
    refuse_debug_build()?;
    let update =
        pending_update(&state.pending).ok_or(crate::messages::NO_UPDATE_AVAILABLE_TO_INSTALL)?;
    refuse_other_windows()?;
    if is_downloaded(&state.downloaded, &update.version) {
        return Ok(());
    }
    let mut meter = DownloadMeter::default();
    native::log_markdown(&crate::messages::update::update_downloading(
        &update.version,
    ));
    let bytes = update
        .download(
            |chunk_length, content_length| {
                if let Some(p) = meter.chunk(chunk_length as u64, content_length, Instant::now()) {
                    let _ = app.emit("update_download_progress", p);
                }
            },
            || {},
        )
        .await
        .map_err(|e| {
            native::log_markdown(&crate::messages::update::update_download_failed(&e));
            e.to_string()
        })?;
    // The throttle may have held back the last chunk: the bar ends full.
    let _ = app.emit("update_download_progress", meter.progress());
    *lock_or_recover(&state.downloaded) = Some(Downloaded {
        version: update.version.clone(),
        update,
        bytes: bytes.into(),
    });
    Ok(())
}

/// Installs the update `download_update` kept. On Windows this starts the
/// installer and quits Studio, so nothing after it runs there.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: tauri::State<'_, UpdaterState>,
) -> Result<(), String> {
    refuse_debug_build()?;
    // Again: one can be opened during the download, which is kept.
    refuse_other_windows()?;
    // Left in place, for another press after an install that failed.
    let held = lock_or_recover(&state.downloaded)
        .clone()
        .ok_or(crate::messages::NO_UPDATE_AVAILABLE_TO_INSTALL)?;
    let _ = app.emit("update_installing", ());
    native::log_markdown(crate::messages::update::UPDATE_DOWNLOADED_INSTALLING);
    held.update.install(held.bytes).map_err(|e| {
        native::log_markdown(&crate::messages::update::update_install_failed(&e));
        undo_quit_for_install(&app);
        e.to_string()
    })?;
    let _ = app.emit("update_ready", ());

    Ok(())
}

/// Earlier versions' release notes for the What's new window (#1013):
/// GitHub's release list, saved in the app's data folder, or that saved copy
/// when GitHub can't be read. `offline` reads only the saved copy, for a
/// Studio whose update checks are off. Off the async runtime: it waits on the
/// network.
#[tauri::command]
pub async fn release_history(
    offline: bool,
) -> Result<native::shared::release_history::History, String> {
    use native::shared::release_history as history;
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let dir = native::shared::paths::get_appdata_dir();
        if offline {
            history::History {
                releases: history::read_cache(&dir),
                from_cache: true,
                error: None,
            }
        } else {
            history::fetch_or_cached(history::RELEASES_URL, &dir)
        }
    }))
    .await
}

/// `cfg!(debug_assertions)` is compile-time info baked into the binary — the
/// frontend has no other way to tell a `tauri build --debug` bundle (still a
/// real installed build, unlike `npm run tauri dev`) apart from a genuine
/// `--release` build, since both go through the same production Vite build
/// and report `import.meta.env.DEV === false`.
#[tauri::command]
pub fn is_debug_build() -> bool {
    cfg!(debug_assertions)
}

/// The git branch of the source tree this binary was built from, for the
/// window title of a build made on this PC (e.g. `local build -
/// test/capture-batch`). Read at call time, so it's the branch checked out
/// when the app launched.
///
/// The path comes from `CARGO_MANIFEST_DIR`, baked in at compile time. On
/// this PC that's the repo; for a CI-built installer it's a CI runner path
/// that doesn't exist on the user's machine, so this returns `None` and the
/// title is unchanged. Plain file reads, no `git` process.
#[tauri::command(async)]
pub fn local_git_branch() -> Option<String> {
    git_branch_from(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
}

/// Whether this is a debug build, or one made on this PC (its source tree is
/// readable, as for [`local_git_branch`]), and not an installed release.
pub(crate) fn is_local_build() -> bool {
    cfg!(debug_assertions) || local_git_branch().is_some()
}

/// Whether this build uses Configuration's GoldSrc Hooks DLL override: a
/// local one ([`is_local_build`]). An installed release always runs the hook DLL it
/// ships with, so an override saved while testing can't apply out of sight
/// (the row is hidden there, `hook_dll_row.js`).
#[tauri::command(async)]
pub fn hook_dll_override_allowed() -> bool {
    is_local_build()
}

/// `path` when this build uses the override, else `None` (the bundled DLL).
pub(crate) fn allowed_hook_dll(path: Option<String>) -> Option<String> {
    path.filter(|_| hook_dll_override_allowed())
}

/// Walks up from `start` to the nearest `.git` and reads its `HEAD`.
/// Handles a worktree, where `.git` is a file holding `gitdir: <path>`.
/// A detached HEAD gives the short commit id instead of a branch.
fn git_branch_from(start: &std::path::Path) -> Option<String> {
    let dot_git = start
        .ancestors()
        .map(|d| d.join(".git"))
        .find(|p| p.exists())?;
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let target = text.trim().strip_prefix("gitdir:")?.trim();
        let target = std::path::PathBuf::from(target);
        if target.is_absolute() {
            target
        } else {
            dot_git.parent()?.join(target)
        }
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty()).then(|| branch.to_string());
    }
    let is_commit = head.len() >= 7 && head.bytes().all(|b| b.is_ascii_hexdigit());
    is_commit.then(|| head[..7].to_string())
}

#[cfg(test)]
mod git_branch_tests {
    use super::git_branch_from;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dodstudio_git_branch_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_branch_from_a_normal_repo_above_the_start_folder() {
        let root = scratch("normal");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(
            root.join(".git/HEAD"),
            "ref: refs/heads/test/capture-batch\n",
        )
        .unwrap();
        let deep = root.join("studio/src-tauri");
        std::fs::create_dir_all(&deep).unwrap();
        assert_eq!(
            git_branch_from(&deep).as_deref(),
            Some("test/capture-batch")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn follows_a_worktree_gitdir_file() {
        let root = scratch("worktree");
        let gitdir = root.join("main/.git/worktrees/wt");
        std::fs::create_dir_all(&gitdir).unwrap();
        std::fs::write(
            gitdir.join("HEAD"),
            "ref: refs/heads/feat/title-branch-name\n",
        )
        .unwrap();
        let wt = root.join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
        assert_eq!(
            git_branch_from(&wt).as_deref(),
            Some("feat/title-branch-name")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_detached_head_gives_the_short_commit() {
        let root = scratch("detached");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(
            root.join(".git/HEAD"),
            "39230c9c0123456789abcdef0123456789abcdef\n",
        )
        .unwrap();
        assert_eq!(git_branch_from(&root).as_deref(), Some("39230c9"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_repo_gives_none() {
        let root = scratch("none");
        // temp_dir() itself is not inside a repo on any machine this runs on.
        assert_eq!(git_branch_from(&root.join("nowhere")), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[tauri::command]
pub fn restart_app(app: AppHandle) {
    // The restart ends this process without the window closing first, so a
    // file opened from Explorer meanwhile goes to a new window (#2080).
    crate::open_files::stop_taking_open_files();
    app.restart();
}

#[cfg(test)]
mod pending_update_tests {
    use super::{begin_check, keep_if_newest, pending_update, refuse_others};
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU64;

    /// A download that fails leaves the update for Download & Install's retry.
    #[test]
    fn reading_the_pending_update_leaves_it_for_a_retry() {
        let slot = Mutex::new(Some("v0.3.0"));
        assert_eq!(pending_update(&slot), Some("v0.3.0"));
        assert_eq!(pending_update(&slot), Some("v0.3.0"));
        assert_eq!(pending_update(&Mutex::new(None::<&str>)), None);
    }

    /// The channel picked before answers late: what it found isn't installed.
    #[test]
    fn a_check_that_ends_after_a_later_one_keeps_nothing() {
        let (slot, checks) = (Mutex::new(None), AtomicU64::new(0));
        let first = begin_check(&checks);
        let second = begin_check(&checks);
        keep_if_newest(&slot, &checks, second, Some("0.3.0"));
        keep_if_newest(&slot, &checks, first, Some("0.3.1-30"));
        assert_eq!(pending_update(&slot), Some("0.3.0"));
        keep_if_newest(&slot, &checks, first, None);
        assert_eq!(pending_update(&slot), Some("0.3.0"));
        keep_if_newest(&slot, &checks, second, None);
        assert_eq!(pending_update(&slot), None);
    }

    #[test]
    fn another_window_refuses_the_install_and_is_counted() {
        assert!(refuse_others(0).is_ok());
        assert!(refuse_others(2).unwrap_err().contains("2 more windows"));
    }
}

#[cfg(test)]
mod update_offer_tests {
    use super::{Channel, Offer, is_offered, update_offer};
    use semver::Version;

    /// What a check on `channel` makes of `remote` while `current` runs, from
    /// real version strings; `is_offered`, which the check calls, must agree.
    fn offer(channel: Channel, current: &str, remote: &str) -> Offer {
        let current = Version::parse(current).unwrap();
        let remote = Version::parse(remote).unwrap();
        let offer = update_offer(channel, &current, &remote);
        assert_eq!(
            is_offered(channel, &current, &remote),
            offer == Offer::Offered
        );
        offer
    }

    #[test]
    fn a_later_experimental_build_is_offered_on_experimental() {
        assert_eq!(
            offer(Channel::Experimental, "0.2.2-23", "0.2.2-24"),
            Offer::Offered
        );
    }

    #[test]
    fn an_earlier_experimental_build_is_refused_on_experimental() {
        assert_eq!(
            offer(Channel::Experimental, "0.2.2-23", "0.2.2-22"),
            Offer::OlderRefused
        );
        assert_eq!(
            offer(Channel::Experimental, "0.2.2-23", "0.2.1-40"),
            Offer::OlderRefused
        );
    }

    #[test]
    fn a_higher_stable_release_is_offered_on_stable() {
        assert_eq!(offer(Channel::Stable, "0.2.0", "0.2.1"), Offer::Offered);
    }

    #[test]
    fn an_older_stable_release_is_refused_on_stable() {
        assert_eq!(
            offer(Channel::Stable, "0.2.1", "0.2.0"),
            Offer::OlderRefused
        );
    }

    #[test]
    fn the_running_version_is_up_to_date_on_either_channel() {
        assert_eq!(offer(Channel::Stable, "0.2.1", "0.2.1"), Offer::UpToDate);
        assert_eq!(
            offer(Channel::Experimental, "0.2.2-23", "0.2.2-23"),
            Offer::UpToDate
        );
    }

    /// Experimental's number is ahead of stable's, so going back to stable
    /// is a lower version, offered because the channel changed.
    #[test]
    fn an_experimental_build_checking_stable_is_offered_the_lower_release() {
        assert_eq!(offer(Channel::Stable, "0.2.2-23", "0.2.1"), Offer::Offered);
    }

    /// Stable 0.3.0 was newer than the experimental 0.3.0-27 out with it:
    /// picking Experimental waits for a build above the running version.
    #[test]
    fn a_stable_build_checking_experimental_is_offered_only_a_newer_build() {
        assert_eq!(
            offer(Channel::Experimental, "0.3.0", "0.3.1-28"),
            Offer::Offered
        );
        for older in ["0.3.0-27", "0.2.2-40"] {
            assert_eq!(
                offer(Channel::Experimental, "0.3.0", older),
                Offer::OlderRefused,
                "{older}"
            );
        }
    }

    /// A pre-release sorts below its plain version, and run numbers compare
    /// as numbers: the order the experimental rule relies on.
    #[test]
    fn semver_puts_a_run_number_below_its_plain_version_and_in_order() {
        let v = |s: &str| Version::parse(s).unwrap();
        assert!(v("0.2.2-23") < v("0.2.2-24"));
        assert!(v("0.2.2-24") < v("0.2.2"));
        assert!(v("0.2.2-9") < v("0.2.2-10"));
    }

    #[test]
    fn only_the_two_channels_parse() {
        assert_eq!(Channel::parse("stable"), Ok(Channel::Stable));
        assert_eq!(Channel::parse("experimental"), Ok(Channel::Experimental));
        assert!(Channel::parse("beta").is_err());
        assert_eq!(Channel::Experimental.name(), "experimental");
        assert_eq!(Channel::Stable.name(), "stable");
    }
}

#[cfg(test)]
mod downloaded_tests {
    use super::{Downloaded, is_downloaded};
    use std::sync::Mutex;

    /// The installer kept after a download is reused for its own version only
    /// (#2206).
    #[test]
    fn a_kept_download_is_reused_for_its_own_version_only() {
        let slot = Mutex::new(Some(Downloaded {
            version: "0.3.0".to_string(),
            update: (),
            bytes: [1u8, 2, 3].into(),
        }));
        assert!(is_downloaded(&slot, "0.3.0"));
        assert!(!is_downloaded(&slot, "0.3.1"));
        assert!(!is_downloaded(&Mutex::new(None::<Downloaded<()>>), "0.3.0"));
    }
}
