// p47_close_prompt.js
// Asks before DoD Studio closes while a protocol-47 Convert or Undo runs
// (#1553), through stop_close_prompt.js. Each demo is two renames, recorded
// before the first, so a close mid-demo is put right the next time Studio
// starts.

import { STRINGS } from './strings.js';
import { p47RunKind, stopP47Run } from './p47_convert_pane.js';
import { confirmCloseAfterStop } from './stop_close_prompt.js';

/**
 * Whether the window may close: true at once when no Convert or Undo runs;
 * otherwise asks, and stops the run after its demo on "Stop and close".
 * `options` are confirmCloseAfterStop's, for tests.
 */
export async function confirmCloseDuringP47({ runKind = p47RunKind, stop = stopP47Run, ...options } = {}) {
  const kind = runKind();
  if (!kind) return true;
  const P = STRINGS.P47;
  return confirmCloseAfterStop({
    stop,
    text: {
      ...P,
      TITLE: P.CLOSE_TITLE(kind),
      MESSAGE: P.closeMessage(kind),
      closeLogLine: (closed) => P.closeLogLine(kind, closed),
      closeStopLogLine: (anyway) => P.closeStopLogLine(kind, anyway),
    },
    ...options,
  });
}
