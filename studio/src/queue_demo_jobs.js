// queue_demo_jobs.js
// Which Master Demo Queue demos have a Split Maps or a Repair running, so a
// remove can refuse them (#2137). A job that ends after its demo left the
// queue would still scan what it wrote into the queue (queue_split.js,
// queue_repair.js), bringing the removed demo's pieces or repaired copy back
// with its work. So every remove (the row's garbage can, the Needs attention
// window, Remove group, the Clear buttons) leaves such a demo in the queue
// and says why, and the copies of one recording (queue_covered_demos.js)
// leave it too; it can go once its job ends.
//
// The jobs register here where they run (splitQueuedDemo, repairQueuedDemo,
// repairAndSplitQueuedDemo), not at their buttons, so a repair started from
// the game's damaged-demo notice counts too.

import { showToast } from './toast.js';
import { pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

/** The kind of job running for a demo, as the refusal names it. */
export const DEMO_JOB = { SPLIT: 'split', REPAIR: 'repair' };

/** The jobs running for each demo path (pathKey), in the order they began. */
const running = new Map();

/**
 * Notes that a `kind` job runs for the demo at `path`. Returns the function
 * that notes its end; call it once, in a `finally`.
 */
export function beginDemoJob(path, kind) {
  const key = pathKey(path);
  running.set(key, [...(running.get(key) || []), kind]);
  let ended = false;
  return () => {
    if (ended) return;
    ended = true;
    const left = (running.get(key) || []).slice();
    left.splice(left.indexOf(kind), 1);
    if (left.length) running.set(key, left);
    else running.delete(key);
  };
}

/** The kind of the first job running for `demo`, or null when none runs. */
export function demoJobOf(demo) {
  return running.get(pathKey(demo?.path || ''))?.[0] ?? null;
}

/** Whether a `kind` job runs for `demo`, whichever began first. */
export function isDemoJobRunning(demo, kind) {
  return (running.get(pathKey(demo?.path || '')) || []).includes(kind);
}

/** The toast refusing to remove `busy` (each with a job running). */
export function busyRemoveText(busy) {
  const W = STRINGS.WORKSPACE;
  if (busy.length === 1) {
    const [demo] = busy;
    const name = demo.name || demo.path;
    return demoJobOf(demo) === DEMO_JOB.REPAIR ? W.removeWhileRepairRefused(name) : W.removeWhileSplitRefused(name);
  }
  return W.removeWhileJobsRefused(busy.length);
}

/**
 * Refuses the demos of `demos` that have a Split or Repair running, with a
 * warning toast saying which and why, and returns the rest: those that can
 * leave the queue now. Call it right before the remove, and again after any
 * confirm the remove awaits, since Split all or Repair all may start a job
 * meanwhile. For a check with no toast, ask demoJobOf.
 */
export function refuseBusyDemos(demos) {
  const busy = demos.filter((d) => demoJobOf(d));
  if (!busy.length) return demos;
  showToast(busyRemoveText(busy), 'warning', 8000);
  return demos.filter((d) => !demoJobOf(d));
}
