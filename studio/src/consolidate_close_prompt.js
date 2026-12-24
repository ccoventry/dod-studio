// consolidate_close_prompt.js
// Asks before DoD Studio closes while the Demo Auditor's Consolidate or its
// Undo moves demos (#872), through stop_close_prompt.js. Every move is on the
// Undo log before it is done, so a close mid-demo loses none; stopping first
// also lets the project's queue follow the demos that moved.

import { STRINGS } from './strings.js';
import { confirmCloseAfterStop } from './stop_close_prompt.js';

/**
 * Whether the window may close: true at once when no demos are moving;
 * otherwise asks, and stops after the demo it is on for "Stop and close".
 * @param {object} demoMoves  auditor_pane.js's: moveKind() is 'run' or 'undo'
 *   while demos move, else null; stopMoving() resolves once it has ended.
 * @param {object} options  confirmCloseAfterStop's, for tests.
 */
export async function confirmCloseDuringConsolidate(demoMoves, options = {}) {
  const kind = demoMoves?.moveKind();
  if (!kind) return true;
  const C = STRINGS.CONSOLIDATE_CLOSE;
  return confirmCloseAfterStop({
    stop: demoMoves.stopMoving,
    text: { ...C, MESSAGE: C.message(kind) },
    ...options,
  });
}
