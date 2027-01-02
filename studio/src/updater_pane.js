import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { checkForUpdate, downloadUpdate, installUpdate, restartApp, getAppVersion, isDebugBuild, localGitBranch } from './ipc_bridge.js';
import { projectLeft } from './batch_marks.js';
import { notify } from './os_notifications.js';
import { STRINGS } from './strings.js';
import { isSavingProject } from './project_file_writes.js';
import { createPlainWindow } from './plain_window.js';
import { isDialogOpenBesides } from './themed_confirm.js';
import { isOlderVersion, showUpdateChip, updateButtonsView, RECHECK_MS } from './update_chip.js';
import { updateDownloadLine, showBytes, showSliding } from './download_progress.js';
import { showPendingNotes } from './whats_new.js';
import { setMenuItemLabel } from './app_menu.js';
import { isClosing, setClosing, showToast } from './toast.js';

function currentChannel() {
  return document.querySelector('#config-update-channel')?.value || 'stable';
}

function setStatus(text) {
  const el = document.querySelector('#update-status-text');
  if (el) el.textContent = text;
}

// The version a check found, the one whose download is kept, and whether it is
// installed: shown on the menu bar's update button (#868), and kept so a later check neither notifies
// again for the same version nor undoes "Restart to update".
// `channel`: the one it was found on.
const found = { version: null, channel: null, downloaded: null, older: false, ready: false, batchRunning: false };
let notifiedVersion = null;
// True from Download & Install's click until it ends: that button stays
// disabled through it whatever a batch does, a second press does nothing, and
// no check for updates runs.
let installing = false;

// Reflected on the Help menu's Check for Updates item (#update-check-btn,
// moved from the footer into #help-menu-panel by #122) and on the update
// button beside Help (#868), which shows without opening the menu.
function setFooterButtonState(updateAvailable, version = null, older = false) {
  found.version = updateAvailable ? version : null;
  found.older = updateAvailable && older;
  showUpdateChip(found);
  const btn = document.querySelector('#update-check-btn');
  if (!btn) return;
  if (updateAvailable && !older) {
    setMenuItemLabel(btn, STRINGS.FOOTER.UPDATE_AVAILABLE_BUTTON);
    btn.title = STRINGS.FOOTER.UPDATE_AVAILABLE_TITLE;
    btn.style.color = 'var(--ok-update)';
    btn.style.borderColor = 'var(--ok-update)';
  } else {
    setMenuItemLabel(btn, STRINGS.FOOTER.CHECK_UPDATES_BUTTON);
    btn.title = STRINGS.FOOTER.CHECK_UPDATES_TITLE;
    btn.style.color = '';
    btn.style.borderColor = '';
  }
}

// A local dev-server session or a debug-profile bundle never carries a real
// channel version, so any comparison against a published manifest reads as
// "different" essentially always — for a local session in particular,
// that's actively backwards (it's typically running the newest code,
// ahead of anything published), not just a noisy false positive.
async function isLocalOrDebugBuild() {
  return import.meta.env.DEV || (await isDebugBuild());
}

// Fetched once at startup rather than re-read per update check — the
// running app's own version never changes without a restart, so there's
// nothing to keep re-fetching. This is also why the OS window title set
// below only ever changes across a relaunch (e.g. after an update installs)
// — flipping the Update Channel dropdown alone changes only which channel
// the *next* check polls, not what build is currently running.
async function displayCurrentVersion() {
  const version = await getAppVersion();
  if (!version) return;
  // Experimental channel versions carry a `-<run number>` suffix (see
  // release_experimental.yml); a stable release never has a `-` at all. But
  // two other cases read identically to that check alone: `npm run tauri dev`
  // (import.meta.env.DEV, true only under the Vite dev server) and
  // `tauri build --debug` (a real bundled install, just not a release-
  // profile binary — cfg!(debug_assertions), read via is_debug_build()).
  // The title gets the whole version, run number included, so two
  // experimental builds can be told apart.
  let buildKind;
  if (import.meta.env.DEV) {
    buildKind = 'local';
  } else if (await isDebugBuild()) {
    buildKind = 'debug';
  } else {
    buildKind = version.includes('-') ? 'experimental' : 'stable';
  }
  // OS window title (taskbar/Alt-Tab), not an in-page element — used to be
  // a footer label (#122) before moving here.
  // Only a build made on this PC can find its source tree, so installers
  // never show a branch.
  const branch = await localGitBranch();
  // Under the Vite dev server the page is served from localhost:<port>;
  // bundled builds use Tauri's own protocol and have no port to show.
  const port = import.meta.env.DEV ? window.location.port : '';
  getCurrentWindow().setTitle(STRINGS.NAV.appWindowTitle(version, buildKind, branch, port)).catch((err) => {
    console.error('Failed to set window title:', err);
  });
  const modalLabel = document.querySelector('#update-modal-current-version');
  if (modalLabel) modalLabel.textContent = STRINGS.UPDATE_MODAL.currentVersionLabel(version);
  const aboutLabel = document.querySelector('#about-modal-version');
  if (aboutLabel) aboutLabel.textContent = STRINGS.UPDATE_MODAL.currentVersionLabel(version);
}

// Counts the checks, so one that ends after a later one began (the channel
// changed meanwhile) doesn't put its own channel's answer on screen.
let checks = 0;

/** Takes the version a check found away: nothing to install is on offer. */
function clearOffer() {
  const downloadBtn = document.querySelector('#download-install-update-btn');
  if (downloadBtn) downloadBtn.style.display = 'none';
  showPendingNotes(null);
  setFooterButtonState(false);
}

/** Another channel was picked: what was found on the last one is not its
 *  newest, and Download & Install would still install it. The offer goes at
 *  once, and the picked channel is asked for its own. Not over a download
 *  under way, which asks once it has stopped (beginDownloadAndInstall), or an
 *  update that waits for its restart. */
function channelChanged() {
  if (installing || found.ready) return;
  clearOffer();
  checkForUpdatesNow();
}

async function checkForUpdatesNow(channel = currentChannel()) {
  // Not over an update being downloaded or installed: the answer would take
  // over its progress line, and hide its button when it finds nothing.
  if (installing) return;
  checks += 1;
  const check = checks;
  if (await isLocalOrDebugBuild()) {
    await reportPublishedVersions();
    return;
  }
  setStatus(STRINGS.UPDATE_MODAL.STATUS_CHECKING);
  const downloadBtn = document.querySelector('#download-install-update-btn');

  let info;
  try {
    info = await checkForUpdate(channel);
    if (check !== checks) return;
  } catch (err) {
    if (check !== checks) return;
    // ipc_bridge.js already toasted the failure — this just reflects it
    // into the modal's inline status line too.
    setStatus(STRINGS.UPDATE_MODAL.STATUS_CHECK_FAILED(err));
    return;
  }
  // Download & Install was pressed while this check waited for its answer.
  if (installing) return;

  if (info) {
    const older = isOlderVersion(info.version, info.current_version);
    setStatus(older
      ? STRINGS.UPDATE_MODAL.statusOlder(info.version, info.current_version)
      : STRINGS.UPDATE_MODAL.STATUS_AVAILABLE(info.version));
    showPendingNotes(info.notes);
    if (downloadBtn) downloadBtn.style.display = 'inline-block';
    found.channel = channel;
    setFooterButtonState(true, info.version, older);
    // Once per version: the check runs again every few hours (#868). An older
    // version is no news.
    if (!older && notifiedVersion !== info.version) {
      notifiedVersion = info.version;
      notify(
        'updates',
        STRINGS.FOOTER.UPDATE_AVAILABLE_BUTTON,
        STRINGS.UPDATE_MODAL.STATUS_AVAILABLE(info.version),
      );
    }
  } else {
    setStatus(STRINGS.UPDATE_MODAL.STATUS_UP_TO_DATE);
    clearOffer();
  }
}

/** Local and debug builds: show the latest version on each channel as
 *  information only. Every published version differs from a local build's,
 *  so the usual "Update available" would always fire; and installing would
 *  quit this dev copy and replace the *installed* app instead. */
async function reportPublishedVersions() {
  setStatus(STRINGS.UPDATE_MODAL.STATUS_CHECKING);
  const downloadBtn = document.querySelector('#download-install-update-btn');
  if (downloadBtn) downloadBtn.style.display = 'none';
  setFooterButtonState(false);
  const [stable, experimental] = await Promise.all(
    ['stable', 'experimental'].map((channel) => checkForUpdate(channel).catch(() => null)),
  );
  setStatus(STRINGS.UPDATE_MODAL.statusLocalBuild(stable?.version, experimental?.version));
}

function showUpdateProgress() {
  const container = document.querySelector('#update-progress-container');
  if (container) container.style.display = 'block';
}

// Restart and Install wait out a running batch (#1085). Called each time a
// batch starts or ends.
function showBatchHold(batchRunning) {
  found.batchRunning = batchRunning;
  showUpdateChip(found);
  const view = updateButtonsView(batchRunning);
  const restartBtn = document.querySelector('#restart-to-apply-btn');
  if (restartBtn) {
    restartBtn.disabled = view.held;
    restartBtn.textContent = view.restartText;
    restartBtn.title = view.restartTitle;
  }
  const downloadBtn = document.querySelector('#download-install-update-btn');
  if (downloadBtn) {
    downloadBtn.disabled = view.held || installing;
    downloadBtn.title = view.installTitle;
  }
}

/** Downloads, then asks what closing asks right before the install closes
 *  Studio, and only then (#2206): a yes can stop a convert, which must not be
 *  for an update that never came, and the project can change and a Review can
 *  start during the download. Only when the user is still at the update window
 *  (`isAtWindow`): a download can take minutes, and its question would land
 *  under a click meant for another one, or Studio close in the middle of
 *  other work. `readyToInstall` resolves false to install nothing. Either way
 *  the download is kept, and a later click reuses it. */
async function beginDownloadAndInstall({ isAtWindow, readyToInstall }) {
  // Before anything is waited for, so a double click can't start two.
  if (installing) return;
  installing = true;
  // Belt and braces: the button is never shown on a local or debug build,
  // and the backend refuses too.
  if (await isLocalOrDebugBuild()) {
    installing = false;
    return;
  }
  const downloadBtn = document.querySelector('#download-install-update-btn');
  const progressContainer = document.querySelector('#update-progress-container');
  setStatus(STRINGS.UPDATE_MODAL.STATUS_DOWNLOADING);
  if (downloadBtn) downloadBtn.disabled = true;
  if (progressContainer) progressContainer.style.display = 'block';
  // Sliding until the first byte count arrives.
  showSliding(document.querySelector('#update-progress-bar'));
  const isOtherChannel = () => found.version && found.channel !== currentChannel();
  const stopped = (status) => {
    installing = false;
    if (downloadBtn) downloadBtn.disabled = found.batchRunning;
    if (progressContainer) progressContainer.style.display = 'none';
    setStatus(status);
    if (isOtherChannel()) channelChanged();
  };
  try {
    await downloadUpdate();
    found.downloaded = found.version;
    showUpdateChip(found);
    // Another channel was picked meanwhile: not this one's version any more.
    if (isOtherChannel()) {
      stopped(STRINGS.UPDATE_MODAL.STATUS_DOWNLOADED_NOT_INSTALLED);
      return;
    }
    setStatus(STRINGS.UPDATE_MODAL.STATUS_DOWNLOADED_ASKING);
    const isWaiting = !isAtWindow();
    if (isWaiting) notify('updates', STRINGS.UPDATE_CHIP.DOWNLOADED, STRINGS.UPDATE_MODAL.DOWNLOADED_NOTIFICATION);
    if (isWaiting || !(await readyToInstall())) {
      stopped(STRINGS.UPDATE_MODAL.STATUS_DOWNLOADED_NOT_INSTALLED);
      return;
    }
    await projectLeft(); // as a close does, once nothing more is asked
    await installUpdate();
    // Still here only where the install doesn't close Studio: update_ready has
    // put Restart to Apply in this button's place.
    installing = false;
  } catch (err) {
    // ipc_bridge.js already toasted, unless the install step had begun and
    // marked Studio as closing (#2012): Studio stays open, so clear it and
    // show that toast now. Leave the button re-enabled so the user can retry
    // rather than getting stuck on a dead "Download & Install".
    if (isClosing()) {
      setClosing(false);
      showToast(STRINGS.IPC.updateInstallFailed(err), 'error');
    }
    stopped(STRINGS.IPC.updateInstallFailed(err));
  }
}

/** Wires the footer's Check for Updates button and the standalone update
 *  modal's controls, listens for download progress/completion, and —
 *  unless `settings.auto_check_updates` is off, or this is a local/debug
 *  build — runs one background check on startup against
 *  `settings.update_channel`. Called once from main.js's DOMContentLoaded,
 *  after settings have loaded (not awaited — fire-and-forget).
 *
 *  `persistSettings` is main.js's persistAppSettings — every other settings
 *  control in the app calls it on change (it's also what refreshes
 *  os_notifications.js's live enabledFlags, per its own comment), but these
 *  three never had a listener wired, so toggling them did nothing until
 *  whatever next unrelated action happened to trigger a save.
 *
 *  `batchGuard` (batch_guard.js) holds Restart and Install during a batch.
 *
 *  `prepareToQuit` (from close_guard.js's createPrepareToQuit) runs what the
 *  window close runs before Install and Restart, which end Studio without the
 *  window's close request: the renders, protocol-47 and unsaved-project
 *  prompts, then the review library and settings saved. False means Studio
 *  stays open: the user cancelled, or the settings save failed and a toast
 *  says so (#2206).
 *
 *  `isReviewing` (review_mode.js) holds both while a Review runs: the game
 *  keeps sending its answers into the open project, after any prompt. */
export async function initUpdater({ settings, persistSettings, batchGuard, prepareToQuit, isReviewing }) {
  const modal = document.querySelector('#update-modal');
  const view = modal && createPlainWindow(modal, document.querySelector('#update-modal-close-btn'));
  displayCurrentVersion();
  batchGuard?.onChange(showBatchHold);

  for (const id of ['#update-check-btn', '#update-chip']) {
    document.querySelector(id)?.addEventListener('click', () => {
      view?.open();
    });
  }

  for (const id of ['#config-update-channel', '#config-auto-check-updates', '#config-notify-updates']) {
    document.querySelector(id)?.addEventListener('change', () => persistSettings?.());
  }
  document.querySelector('#config-update-channel')?.addEventListener('change', channelChanged);

  document.querySelector('#check-updates-now-btn')
    ?.addEventListener('click', () => checkForUpdatesNow());

  // A batch, a Review or a save still being written that would lose work if
  // Studio ended now (#2206). The unsaved-project prompt can't see that save:
  // it can be of a project that isn't open any more, on a slow drive.
  const refuseNow = () => {
    if (batchGuard?.refuseDuringBatch()) return true;
    if (isReviewing()) {
      showToast(STRINGS.UPDATE_MODAL.REVIEW_RUNNING_TOAST, 'warning');
      return true;
    }
    if (!isSavingProject()) return false;
    showToast(STRINGS.UPDATE_MODAL.PROJECT_SAVING_TOAST, 'warning');
    return true;
  };
  // Right before Studio ends: the restart, or on Windows the install (#2206).
  const readyToQuit = async () => !refuseNow() && (await prepareToQuit());

  const isAtWindow = () => modal?.style.display !== 'none' && !isDialogOpenBesides(modal);

  document.querySelector('#download-install-update-btn')
    ?.addEventListener('click', () => {
      // Said now rather than after the download, which would be for nothing.
      if (!refuseNow()) beginDownloadAndInstall({ isAtWindow, readyToInstall: readyToQuit });
    });

  document.querySelector('#restart-to-apply-btn')?.addEventListener('click', async () => {
    // app.restart() is a hard process restart — it never goes through the
    // window's onCloseRequested handler (close_guard.js), so it runs the
    // close's own steps here: without them, settings, the review library and
    // the open project changed since their last save are lost the moment the
    // app relaunches (#2206).
    if (!(await readyToQuit())) return;
    // The restart tears the webview down as a close does (#2012); a restart
    // that fails leaves Studio open, so its errors show again.
    setClosing(true);
    await projectLeft(); // as a close does, once nothing more is asked
    try {
      await restartApp();
    } catch (err) {
      setClosing(false);
      throw err;
    }
  });

  // Throttled to ~33 ms in Rust (download_progress.rs), the last count
  // always sent; then the install, which can't be measured (#957).
  listen('update_download_progress', (event) => {
    const { downloaded, total } = event.payload || {};
    showUpdateProgress();
    showBytes(document.querySelector('#update-progress-bar'), downloaded, total);
    setStatus(updateDownloadLine(event.payload));
  });

  // The installer closes Studio once this step starts (#2012).
  listen('update_installing', () => {
    setClosing(true);
    showUpdateProgress();
    showSliding(document.querySelector('#update-progress-bar'));
    setStatus(STRINGS.UPDATE_MODAL.STATUS_INSTALLING);
  });

  listen('update_ready', () => {
    found.ready = true;
    const container = document.querySelector('#update-progress-container');
    if (container) container.style.display = 'none';
    showUpdateChip(found);
    setStatus(STRINGS.UPDATE_MODAL.STATUS_READY);
    const downloadBtn = document.querySelector('#download-install-update-btn');
    if (downloadBtn) downloadBtn.style.display = 'none';
    const restartBtn = document.querySelector('#restart-to-apply-btn');
    if (restartBtn) restartBtn.style.display = 'inline-block';
    notify(
      'updates',
      STRINGS.UPDATE_MODAL.RESTART_BUTTON,
      STRINGS.UPDATE_MODAL.STATUS_READY,
    );
  });

  if (settings?.auto_check_updates === false) return;
  if (await isLocalOrDebugBuild()) return;
  checkForUpdatesNow(settings?.update_channel || 'stable');
  // A Studio left open all day still hears of a release (#868). The box and
  // the channel are read each time, so unticking it stops these too; and
  // nothing re-checks over a download, or an update waiting for its restart.
  setInterval(() => {
    if (found.ready) return;
    if (document.querySelector('#config-auto-check-updates')?.checked === false) return;
    checkForUpdatesNow();
  }, RECHECK_MS);
}
