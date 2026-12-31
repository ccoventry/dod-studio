// guarded_launch.js — the "Day of Defeat Is Already Running" window, for a
// preview, a batch and Launch Game. Starting HLAE while an earlier hl.exe or
// hlae.exe is still open corrupts the new session, so a pane whose
// checkEngineProcesses() found one parks its launch here until the window is
// answered: Force Relaunch closes the game and runs it, Cancel or Esc drops it.

import { killEngineProcesses } from './ipc_bridge.js';
import { createPlainWindow } from './plain_window.js';
import { STRINGS } from './strings.js';

/** How long Windows gets to let go of the closed game's files. */
const AFTER_CLOSE_MS = 500;

/** The launch waiting for an answer, `{ run }`, or null. */
let pendingLaunch = null;

/** The window (createPlainWindow), or null on a page without it. */
let view = null;

/** Asks before `runFn` (no arguments) runs, once the running game is closed.
 *
 *  `forBatch`: a capture batch, which fails for a different reason. `button`:
 *  what started the launch; it gets the focus back, which it lost when it was
 *  greyed out for the checks before this. */
export function requestProcessGuardedLaunch(runFn, { forBatch = false, button = null } = {}) {
  pendingLaunch = { run: runFn };
  writeWords(forBatch);
  view?.open(null, () => button);
}

// The window is shared, so its wording has to match whichever launch waits. A
// preview corrupts a session quietly; a batch is refused outright by the
// engine, and only after every demo has already been patched.
function writeWords(forBatch) {
  const parts = [
    ['#process-modal-title', forBatch ? 'TITLE_BATCH' : 'TITLE'],
    ['#process-modal-body', forBatch ? 'BODY_BATCH' : 'BODY'],
  ];
  for (const [selector, key] of parts) {
    const el = document.querySelector(selector);
    if (!el) continue;
    // Both the attribute and the text: the text is what is on screen now, the
    // attribute is what a later language switch re-reads.
    el.dataset.str = `PROCESS_DETECTOR_MODAL.${key}`;
    el.textContent = STRINGS.PROCESS_DETECTOR_MODAL[key];
  }
}

/** Closes the running game, then runs the launch that waited, unless it was
 *  cancelled meanwhile. `button` is greyed out while the game closes. */
async function forceRelaunch(button) {
  const asked = pendingLaunch;
  if (!asked) return;
  button.disabled = true;
  try {
    await killEngineProcesses();
  } catch {
    // Already toasted by ipc_bridge.js.
  }
  await new Promise((resolve) => { setTimeout(resolve, AFTER_CLOSE_MS); });
  button.disabled = false;
  if (pendingLaunch !== asked) return;
  pendingLaunch = null;
  view?.close();
  await asked.run();
}

/** Wires the window's buttons and Esc. Called once, as the page loads. */
export function startGuardedLaunch() {
  const force = document.querySelector('#process-modal-force-relaunch-btn');
  force?.addEventListener('click', () => forceRelaunch(force));
  const modal = document.querySelector('#process-detector-modal');
  if (!modal) return;
  view = createPlainWindow(modal, document.querySelector('#process-modal-cancel-btn'), {
    onClose: () => { pendingLaunch = null; },
  });
}
