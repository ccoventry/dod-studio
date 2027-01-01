// p47_close_prompt.js
// Asks before DoD Studio closes while a protocol-47 Convert or Undo runs
// (#1553). Each demo is two renames, recorded before the first, so a close
// mid-demo is put right the next time Studio starts; still, stopping after
// the demo it is on leaves nothing half done. The yes asks the run to stop
// and says so while it waits; a demo on a slow drive can take a while, so
// after a few seconds "Close anyway" is offered (recovery handles the rest).

import { themedConfirm, dismissThemedConfirm } from './themed_confirm.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { p47RunKind, stopP47Run } from './p47_convert_pane.js';

/** How long "Stopping after this demo…" shows before "Close anyway" is
 *  offered. */
const CLOSE_ANYWAY_AFTER_MS = 10000;

const delay = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/**
 * Whether the window may close: true at once when no Convert or Undo runs;
 * otherwise asks, and on "Stop and close" stops the run after its demo,
 * showing that it is stopping, and resolves true once it has ended or the
 * user picked "Close anyway".
 */
export async function confirmCloseDuringP47({
  runKind = p47RunKind,
  stop = stopP47Run,
  confirm = themedConfirm,
  dismiss = dismissThemedConfirm,
  wait = delay,
  closeAnywayAfterMs = CLOSE_ANYWAY_AFTER_MS,
  log = logFrontendEvent,
} = {}) {
  const kind = runKind();
  if (!kind) return true;
  const P = STRINGS.P47;
  const close = await confirm(P.closeMessage(kind), {
    title: P.CLOSE_TITLE(kind),
    confirmLabel: P.CLOSE_BUTTON,
    cancelLabel: P.KEEP_OPEN_BUTTON,
    destructive: true,
    // As in render_close_prompt.js. The boxes below need none: whatever takes
    // their place, the run's own end settles the wait.
    replacedAnswer: false,
  });
  log(P.closeLogLine(kind, close));
  if (!close) return false;
  const ended = stop().then(() => 'ended');
  // A wait the code ends: no buttons until "Close anyway" is offered.
  confirm(P.STOPPING_MESSAGE, { title: P.CLOSE_TITLE(kind), hideConfirm: true, hideCancel: true });
  const first = await Promise.race([ended, wait(closeAnywayAfterMs).then(() => 'slow')]);
  if (first === 'slow') {
    const anyway = confirm(P.STILL_STOPPING_MESSAGE, {
      title: P.CLOSE_TITLE(kind),
      confirmLabel: P.CLOSE_ANYWAY_BUTTON,
      hideCancel: true,
      destructive: true,
    }).then((yes) => (yes ? 'anyway' : ended));
    const how = await Promise.race([ended, anyway]);
    log(P.closeStopLogLine(kind, how === 'anyway'));
    if (how === 'anyway') return true;
  }
  dismiss(false);
  return true;
}
