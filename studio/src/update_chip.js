// update_chip.js
// The menu bar's update button (#868): beside Help, it says an update is
// out, or downloaded and waiting for a restart, without opening a menu.
// Clicking it opens the update window. updater_pane.js drives it.

import { STRINGS } from './strings.js';

/**
 * What the button shows: hidden with no update, "Update 0.2.1 available"
 * once a check finds one, "Install the update" once that one is downloaded
 * and waits for a press, "Restart to update" once it is installed, or
 * "Restart after the batch" while a capture batch runs. `older`: the version
 * found is below the running one, so the button says it goes back.
 * `state` is `{ version: string|null, downloaded: string|null, older: boolean,
 * ready: boolean, batchRunning: boolean }`; `downloaded` is the version kept (#2206).
 */
export function updateChipView({ version = null, downloaded = null, older = false, ready = false, batchRunning = false } = {}) {
  const S = STRINGS.UPDATE_CHIP;
  if (ready && batchRunning) return { hidden: false, text: S.RESTART_AFTER_BATCH, title: S.RESTART_AFTER_BATCH_TITLE };
  if (ready) return { hidden: false, text: S.READY, title: S.READY_TITLE };
  if (version && version === downloaded) return { hidden: false, text: S.DOWNLOADED, title: S.DOWNLOADED_TITLE };
  if (version && older) return { hidden: false, text: S.goBack(version), title: S.GO_BACK_TITLE };
  if (version) return { hidden: false, text: S.available(version), title: S.AVAILABLE_TITLE };
  return { hidden: true, text: '', title: '' };
}

/** `X.Y.Z` or `X.Y.Z-N` as its numbers, a release (no `-N`) above every
 *  experimental build of its number; null for anything else. */
function versionNumbers(version) {
  const match = /^v?(\d+)\.(\d+)\.(\d+)(?:-(\d+))?$/.exec(version || '');
  return match && [1, 2, 3, 4].map((i) => (match[i] === undefined ? Infinity : Number(match[i])));
}

/** Whether `found` is a lower version than the `running` one: the other
 *  channel's newest can be. False when either can't be read. */
export function isOlderVersion(found, running) {
  const [a, b] = [versionNumbers(found), versionNumbers(running)];
  if (!a || !b) return false;
  const at = a.findIndex((number, i) => number !== b[i]);
  return at >= 0 && a[at] < b[at];
}

/** Shows `state` on the button, if the page has one. */
export function showUpdateChip(state) {
  const chip = document.querySelector('#update-chip');
  if (!chip) return;
  const view = updateChipView(state);
  chip.hidden = view.hidden;
  chip.textContent = view.text;
  chip.title = view.title;
}

/**
 * The update window's Restart to Apply and Download & Install while
 * `batchRunning`. Both wait: a restart ends Studio's watch of the batch, and on
 * Windows the installer closes Studio. Neither happens by itself when the
 * batch ends, since a restart would lose the batch's unsaved results.
 */
export function updateButtonsView(batchRunning) {
  const S = STRINGS.UPDATE_MODAL;
  if (!batchRunning) return { held: false, restartText: S.RESTART_BUTTON, restartTitle: '', installTitle: '' };
  return {
    held: true,
    restartText: S.RESTART_AFTER_BATCH_BUTTON,
    restartTitle: S.RESTART_AFTER_BATCH_TITLE,
    installTitle: S.INSTALL_AFTER_BATCH_TITLE,
  };
}

/**
 * While Studio stays open, how often the background check runs again, so a
 * release that comes out after start-up still shows (#868).
 */
export const RECHECK_MS = 4 * 60 * 60 * 1000;
