// backup_close_prompt.js
// Asks before DoD Studio closes while the Backups tab copies demos (#1331).
// The yes stops the job first, so no partial copy stays in the backup folder
// and what was copied is remembered.

import { isBackingUp, stopBackup } from './backup_pane.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { themedConfirm } from './themed_confirm.js';

/** How long a close waits for the job to stop. It stops between two reads of
 *  1 MB, so only a drive that hangs takes this long; the partial copy it
 *  leaves is removed by a later backup. */
const STOP_WAIT_MS = 5000;

const delay = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/** Whether the window may close: true at once when nothing is backed up;
 *  otherwise asks, and on "Stop and close" stops the job first. */
export async function confirmCloseDuringBackup({
  isRunning = isBackingUp,
  stop = stopBackup,
  confirm = themedConfirm,
  wait = delay,
  log = logFrontendEvent,
} = {}) {
  if (!isRunning()) return true;
  const S = STRINGS.BACKUPS;
  const close = await confirm(S.CLOSE_MESSAGE, {
    title: S.CLOSE_TITLE,
    confirmLabel: S.CLOSE_BUTTON,
    cancelLabel: S.KEEP_OPEN_BUTTON,
    destructive: true,
  });
  log(S.closeLogLine(close));
  if (!close) return false;
  await Promise.race([stop(), wait(STOP_WAIT_MS)]);
  return true;
}
