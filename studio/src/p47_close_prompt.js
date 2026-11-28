// p47_close_prompt.js
// Asks before DoD Studio closes while a protocol-47 Convert or Undo runs
// (#1553). Each demo is two renames, recorded before the first, so a close
// mid-demo is put right the next time Studio starts; still, stopping after
// the demo it is on leaves nothing half done. The yes asks the run to stop,
// waits for it, then lets the window close.

import { themedConfirm } from './themed_confirm.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { p47RunKind, stopP47Run } from './p47_convert_pane.js';

/**
 * Whether the window may close: true at once when no Convert or Undo runs;
 * otherwise asks, and on "Stop and close" stops the run after its demo and
 * resolves true once it has ended.
 */
export async function confirmCloseDuringP47({
  runKind = p47RunKind,
  stop = stopP47Run,
  confirm = themedConfirm,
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
  });
  log(P.closeLogLine(kind, close));
  if (close) await stop();
  return close;
}
