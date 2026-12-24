// project_folders.js
// Tells the backend which folders the open project keeps for this PC (#1085):
// settings.json, all it can read by itself, holds Configuration's alone, so a
// take captured to a drive only the project names couldn't be deleted or
// cleaned up (#1529), and its renders followed the wrong list. The backend's
// half, and what it does with them, is project_folders.rs.

import { setProjectFolders, renameProject, logFrontendEvent } from './ipc_bridge.js';
import { ownFolders } from './project_settings_logic.js';
import { projectFoldersNotSentLine, projectRenameNotSentLine } from './project_log.js';

/** How long after the last edit a changed list is sent: a folder's path is
 *  typed one key at a time, and a first save names its project's file. */
const FOLDERS_SETTLE_MS = 400;

// What the backend was told last, as JSON, so nothing is sent twice.
let lastSent = null;
let timer = null;

function cancelPending() {
  if (timer !== null) clearTimeout(timer);
  timer = null;
}

/**
 * Sends the folders of the open project now. `key` names it, its file or an
 * id until it has one (null: none is open), `block` is its settings block and `pcId` this PC.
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

/** Tells the backend the open project, named `from` until now, is the file
 *  `to`, so its renders and the recovery file name it that too. Send its
 *  folders under `to` first. A failure is logged; the renders queued before
 *  then keep the folders they have. */
export function sendProjectRename(from, to) {
  renameProject(from, to).catch((err) => logFrontendEvent(projectRenameNotSentLine(to, err)));
}

/** Forgets what was sent: a reloaded page's backend still holds the project
 *  the page had open. */
export function resetProjectFolders() {
  cancelPending();
  lastSent = null;
}
