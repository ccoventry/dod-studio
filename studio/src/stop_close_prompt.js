// stop_close_prompt.js
// Asks before DoD Studio closes while a job that moves or renames the user's
// demos runs: the protocol-47 Convert (#1553) and the Demo Auditor's
// Consolidate (#872). A close mid-demo is put right later, but stopping after
// the demo it is on leaves nothing half done. The yes asks the job to stop and
// says so while it waits; a demo on a slow drive can take a while, so after a
// few seconds "Close anyway" is offered.

import { themedConfirm, dismissThemedConfirm } from './themed_confirm.js';
import { logFrontendEvent } from './ipc_bridge.js';

/** How long the stopping line shows before "Close anyway" is offered. */
const CLOSE_ANYWAY_AFTER_MS = 10000;

const delay = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/**
 * Asks, and on "Stop and close" stops the job and waits for it. Resolves true
 * when the window may close: the job ended, or the user picked "Close
 * anyway". The caller only asks while the job runs.
 * @param {object} job  stop() ends it and resolves once it has; `text` is what
 *   the prompt says: TITLE, MESSAGE, CLOSE_BUTTON, KEEP_OPEN_BUTTON,
 *   STOPPING_MESSAGE, STILL_STOPPING_MESSAGE, CLOSE_ANYWAY_BUTTON, and the
 *   activity log's closeLogLine(closed) and closeStopLogLine(anyway).
 *   The rest is swappable for tests.
 */
export async function confirmCloseAfterStop({
  stop,
  text,
  confirm = themedConfirm,
  dismiss = dismissThemedConfirm,
  wait = delay,
  closeAnywayAfterMs = CLOSE_ANYWAY_AFTER_MS,
  log = logFrontendEvent,
}) {
  const title = text.TITLE;
  const close = await confirm(text.MESSAGE, {
    title,
    confirmLabel: text.CLOSE_BUTTON,
    cancelLabel: text.KEEP_OPEN_BUTTON,
    destructive: true,
  });
  log(text.closeLogLine(close));
  if (!close) return false;
  const ended = stop().then(() => 'ended');
  // A wait the code ends: no buttons until "Close anyway" is offered.
  confirm(text.STOPPING_MESSAGE, { title, hideConfirm: true, hideCancel: true });
  const first = await Promise.race([ended, wait(closeAnywayAfterMs).then(() => 'slow')]);
  if (first === 'slow') {
    const anyway = confirm(text.STILL_STOPPING_MESSAGE, {
      title,
      confirmLabel: text.CLOSE_ANYWAY_BUTTON,
      hideCancel: true,
      destructive: true,
    }).then((yes) => (yes ? 'anyway' : ended));
    const how = await Promise.race([ended, anyway]);
    log(text.closeStopLogLine(how === 'anyway'));
    if (how === 'anyway') return true;
  }
  dismiss(false);
  return true;
}
