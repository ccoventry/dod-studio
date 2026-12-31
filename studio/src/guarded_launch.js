// guarded_launch.js — the "Day of Defeat Is Already Running" window, for a
// preview, a batch and Launch Game. Starting HLAE while an earlier hl.exe or
// hlae.exe is still open corrupts the new session, so a pane whose
// checkEngineProcesses() found one parks its launch here until the window is
// answered: Force Relaunch closes the game and runs it, Cancel drops it.

import { killEngineProcesses } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

let pendingLaunch = null;

function showProcessDetectorModal() {
  const modal = document.querySelector('#process-detector-modal');
  if (modal) modal.style.display = 'flex';
}

function hideProcessDetectorModal() {
  const modal = document.querySelector('#process-detector-modal');
  if (modal) modal.style.display = 'none';
}

/** Parks a launch intent behind the Half-Life Preview Detector modal —
 *  `runFn` is invoked (no args) once the user picks "Force Relaunch" and any
 *  prior hl.exe/hlae.exe instance has been killed. Exported so other panes
 *  can reuse the same guarded-launch flow instead of duplicating it.
 *
 *  Pass `{ forBatch: true }` for a capture batch, which fails for a different
 *  reason. */
export function requestProcessGuardedLaunch(runFn, options = {}) {
  pendingLaunch = { run: runFn };
  applyProcessModalCopy(options.forBatch === true);
  showProcessDetectorModal();
}

// The modal is shared, so its wording has to match whichever intent parked the
// launch. A preview corrupts a session quietly; a batch is refused outright by
// the engine, and only after every demo has already been patched.
function applyProcessModalCopy(forBatch) {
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

/** Wires the window's buttons. Called once, as the page loads. */
export function startGuardedLaunch() {
  const processModalForceRelaunchBtn = document.querySelector('#process-modal-force-relaunch-btn');
  if (processModalForceRelaunchBtn) {
    processModalForceRelaunchBtn.addEventListener('click', async () => {
      if (!pendingLaunch) {
        hideProcessDetectorModal();
        return;
      }
      const { run } = pendingLaunch;
      processModalForceRelaunchBtn.disabled = true;
      try {
        await killEngineProcesses();
      } catch {
        // Already toasted by ipc_bridge.js.
      }
      await new Promise(resolve => setTimeout(resolve, 500));
      processModalForceRelaunchBtn.disabled = false;
      pendingLaunch = null;
      hideProcessDetectorModal();
      await run();
    });
  }

  const processModalCancelBtn = document.querySelector('#process-modal-cancel-btn');
  if (processModalCancelBtn) {
    processModalCancelBtn.addEventListener('click', () => {
      pendingLaunch = null;
      hideProcessDetectorModal();
    });
  }
}
