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

/** Notes that `demo` is out of the queue until its replacements are in.
 *  Returns the function that notes the swap's end; call it once, in a
 *  `finally`. */
export function beginDemoSwap(demo) {
  out.push(demo);
  return () => { out = out.filter((d) => d !== demo); };
}

/** `demos` as a project file holds them: with the ones out for a swap. */
export function withSwappedDemos(demos) {
  const missing = out.filter((d) => !demos.includes(d));
  return missing.length ? [...demos, ...missing] : demos;
}

/** Whether what `written` (`[{ path, index }]`) stands for the original with
 *  is among `demos`: its first map's piece, or any piece when that map was
 *  left out as too short. */
export function swapCameIn(written, demos) {
  if (written.some((w) => w.index === 0)) return Boolean(firstMapPieceIn(written, demos));
  return written.some((w) => demos.some((d) => samePath(d.path, w.path)));
}

/** Puts `demo` back with `putBackDemo` when its swap brought nothing in, and
 *  says so. */
export function putBackAfterSwap(demo, putBackDemo) {
  const name = demo.name || fileNameOf(demo.path);
  putBackDemo(demo);
  logFrontendEvent(STRINGS.WORKSPACE.swapPutBackLog(name));
  showToast(STRINGS.WORKSPACE.swapPutBack(name), 'warning', 10000);
}
