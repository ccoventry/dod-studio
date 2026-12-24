// project_folders.js
// Tells the backend which folders the open project keeps for this PC (#1085):
// settings.json, all it can read by itself, holds Configuration's alone, so a
// take captured to a drive only the project names couldn't be deleted or
// cleaned up (#1529), and its renders followed the wrong list. The backend's
// half, and what it does with them, is project_folders.rs.

import { setProjectFolders, logFrontendEvent } from './ipc_bridge.js';
import { ownFolders } from './project_settings_logic.js';
import { projectFoldersNotSentLine } from './project_log.js';

/** How long after the last edit a changed list is sent: a folder's path is
 *  typed one key at a time. */
const FOLDERS_SETTLE_MS = 400;

// What the backend was told last, as JSON, so nothing is sent twice.
let lastSent = null;
let timer = null;

function cancelPending() {
  if (timer !== null) clearTimeout(timer);
  timer = null;
}

/**
 * Sends the folders of the open project now. `key` names it for this run
 * (null: none is open), `block` is its settings block and `pcId` this PC.
 * A failure is logged; the backend then goes on with the folders it has, and
 * refuses to delete a take outside them.
 */
export function sendProjectFolders(key, block, pcId) {
  cancelPending();
  const open = block ? key : null;
  const { capture, exports } = ownFolders(block, pcId);
  const now = JSON.stringify([open, capture, exports]);
  if (now === lastSent) return;
  lastSent = now;
  setProjectFolders(open, capture, exports).catch((err) => {
    lastSent = null; // so the next change sends them again
    logFrontendEvent(projectFoldersNotSentLine(err));
  });
}

/** [`sendProjectFolders`] once an edit has settled; `read()` then returns its
 *  arguments, `[key, block, pcId]`. */
export function sendProjectFoldersSoon(read) {
  cancelPending();
  timer = setTimeout(() => sendProjectFolders(...read()), FOLDERS_SETTLE_MS);
}

/** Forgets what was sent: a reloaded page's backend still holds the project
 *  the page had open. */
export function resetProjectFolders() {
  cancelPending();
  lastSent = null;
}
