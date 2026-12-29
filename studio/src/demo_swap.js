// demo_swap.js
// A queued demo whose Split or Repair wrote its replacements leaves the queue
// before they are scanned in, and its highlights' work moves to them only
// after (queue_split.js, queue_repair.js). Until then the work is in no row:
// a project saved meanwhile (Save Project, Save & Close) left the demo and its
// marks out, and when the scan brought nothing in (Cancel Scan, a file that
// couldn't be read) they were gone for good. So the project file keeps such a
// demo until the swap ends (project_session.js), and a swap that brought
// nothing in puts it back.

import { logFrontendEvent } from './ipc_bridge.js';
import { fileNameOf, samePath } from './path_display.js';
import { firstMapPieceIn } from './split_carry.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** The demos out of the queue for a swap now. */
let out = [];

/** Whether what `written` (`[{ path, index }]`) stands for the original with
 *  is among `demos`: its first map's piece, or any piece when that map was
 *  left out as too short. */
export function swapCameIn(written, demos) {
  if (written.some((w) => w.index === 0)) return Boolean(firstMapPieceIn(written, demos));
  return written.some((w) => demos.some((d) => samePath(d.path, w.path)));
}

/** `demos` with `back` in them again, each in place of a row with its path: a
 *  folder scan that was under way can have read its file in anew, with none
 *  of its marks. */
function withBack(demos, back) {
  const missing = back.filter((d) => !demos.includes(d));
  if (!missing.length) return demos;
  return [...demos.filter((d) => !missing.some((m) => samePath(m.path, d.path))), ...missing];
}

/** `demos` as a project file holds them: with the ones out for a swap. */
export function withSwappedDemos(demos) {
  return withBack(demos, out);
}

/**
 * Notes that `demo` is out of the queue until `written`, what stands for it,
 * is scanned in. Returns the function that ends the swap, for a `finally`, so
 * it does so when the scan threw too: it calls `carry()`, which moves the
 * demo's work, when `written` came in, and otherwise (the scan was cancelled or
 * couldn't read the file) puts the demo back and says so. `getDemos()` is the
 * queue and `replaceDemos(demos)` makes `demos` the queue.
 */
export function beginDemoSwap(demo, written, { getDemos, replaceDemos }) {
  out.push(demo);
  return (carry) => {
    const cameIn = swapCameIn(written, getDemos());
    out = out.filter((d) => d !== demo);
    if (cameIn) carry();
    if (cameIn || getDemos().includes(demo)) return;
    const name = demo.name || fileNameOf(demo.path);
    replaceDemos(withBack(getDemos(), [demo]));
    logFrontendEvent(STRINGS.WORKSPACE.swapPutBackLog(name));
    showToast(STRINGS.WORKSPACE.swapPutBack(name), 'warning', 10000);
  };
}
