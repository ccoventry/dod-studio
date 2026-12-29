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
import { fileNameOf, pathKey } from './path_display.js';
import { holdWork } from './running_work.js';
import { STRINGS } from './strings.js';

/** The kind of job running for a demo, as the refusal names it. */
export const DEMO_JOB = { SPLIT: 'split', REPAIR: 'repair' };

/** The jobs running, in the order they began: `{ key, kind }`, `key` being
 *  the pathKey of the demo's file, which can change while a job runs. */
let running = [];

/**
 * Notes that a `kind` job runs for the demo at `path`. Returns the function
 * that notes its end; call it once, in a `finally`. The job is on the list
 * closing and updating ask from too, until the demo's marks are on what it
 * wrote: a project saved before that would have neither.
 */
export function beginDemoJob(path, kind) {
  const job = { key: pathKey(path), kind };
  running.push(job);
  const endWork = holdWork(kind === DEMO_JOB.SPLIT ? 'split' : 'repair', { name: fileNameOf(path) });
  return () => {
    running = running.filter((j) => j !== job);
    endWork();
  };
}

/** The demo at `from` was pointed at `to` (an identical copy, Locate…): its
 *  jobs go with it, since what they write still comes back to its row. */
export function renameDemoJobs(from, to) {
  const [old, now] = [pathKey(from), pathKey(to)];
  running.forEach((j) => { if (j.key === old) j.key = now; });
}

/** The kinds of the jobs running for `demo`. */
function jobKinds(demo) {
  const key = pathKey(demo?.path || '');
  return running.filter((j) => j.key === key).map((j) => j.kind);
}

/** The kind of the first job running for `demo`, or null when none runs. */
export function demoJobOf(demo) {
  return jobKinds(demo)[0] ?? null;
}

/** Whether a `kind` job runs for `demo`, whichever began first. */
export function isDemoJobRunning(demo, kind) {
  return jobKinds(demo).includes(kind);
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
