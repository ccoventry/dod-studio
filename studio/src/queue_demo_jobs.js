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
// repairAndSplitQueuedDemo, and Add its maps / Add its repair, #1735:
// addSplitPieces as a split, addQueuedRepair as a repair), not at their
// buttons, so a repair started from the game's damaged-demo notice counts too.

import { showToast } from './toast.js';
import { fileNameOf, pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

/** The kind of job running for a demo, as the refusal names it: a Repair &
 *  Split is one job, held through its repair, its split and its pieces' scan. */
export const DEMO_JOB = { SPLIT: 'split', REPAIR: 'repair', REPAIR_SPLIT: 'repair-split' };

/** The jobs running, in the order they began: `{ key, path, kind }`, `key`
 *  being the pathKey of the demo's file and `path` the file as given (for a
 *  refusal to name), both of which can change while a job runs. */
let running = [];

/** The Split all and Repair all runs under way (`DEMO_JOB.SPLIT` or
 *  `DEMO_JOB.REPAIR` each): between one demo's job and the next, while the
 *  next demo is checked, `running` is empty, yet the run goes on with this
 *  project's demos (#2262). */
let runs = [];

/** Rescan Recent Sessions runs under way: it opens other sessions quietly
 *  and reopens the first at the end, so a job begun meanwhile (from the
 *  game's damaged-demo notice, which sits above its window) would end in
 *  another session (#2262). */
let rescans = 0;

/** Who hears of every change to `running` (watchDemoJobs). */
const watchers = new Set();
const tellWatchers = () => watchers.forEach((heard) => heard());

/** Calls `heard()` each time a Split or Repair of a queued demo begins, ends
 *  or follows its demo to another file, for a page outside the queue that
 *  offers the same work (the Demo Analyzer). Returns the function that stops it. */
export function watchDemoJobs(heard) {
  watchers.add(heard);
  return () => { watchers.delete(heard); };
}

/**
 * Notes that a `kind` job runs for the demo at `path`. Returns the function
 * that notes its end; call it once, in a `finally`.
 */
export function beginDemoJob(path, kind) {
  const job = { key: pathKey(path), path, kind };
  running.push(job);
  tellWatchers();
  return () => {
    running = running.filter((j) => j !== job);
    tellWatchers();
  };
}

/** The files a Repair & Split outside the queue works on, as pathKeys: the
 *  Demo Analyzer's and the Damaged Demos tab's. What it writes goes into no
 *  project, so the demo's row and the project may go meanwhile: it is no job in
 *  `running`, and only keeps the queue's own repair off the same file. */
let outsideRepairs = [];

/** Notes that a Repair & Split outside the queue works on the file at `path`.
 *  Returns the function that notes its end; call it once, in a `finally`. */
export function beginOutsideRepair(path) {
  const repair = { key: pathKey(path) };
  outsideRepairs.push(repair);
  return () => { outsideRepairs = outsideRepairs.filter((r) => r !== repair); };
}

/** Whether a Repair & Split outside the queue works on `demo`'s file. */
export function isRepairedOutside(demo) {
  const key = pathKey(demo?.path || '');
  return outsideRepairs.some((r) => r.key === key);
}

/**
 * Notes that a Split all (`kind` DEMO_JOB.SPLIT) or Repair all
 * (DEMO_JOB.REPAIR) run is under way, so the project stays open for the
 * whole run and not only while each demo's job runs. Returns the function
 * that notes its end; call it once, in a `finally`.
 */
export function beginDemoJobRun(kind) {
  const run = { kind };
  runs.push(run);
  return () => { runs = runs.filter((r) => r !== run); };
}

/**
 * Notes that a Rescan Recent Sessions run is opening other sessions, from
 * its first open to its reopen of the session that was open before. Returns
 * the function that notes its end; call it once, in a `finally`.
 */
export function holdDemoJobsForRescan() {
  rescans += 1;
  let held = true;
  return () => {
    if (held) rescans -= 1;
    held = false;
  };
}

/**
 * While a Rescan Recent Sessions run opens other sessions, refuses a Split
 * or Repair of the demo at `path` with a warning toast and returns true for
 * the caller to start nothing; otherwise returns false (#2262). The job
 * would end after the run had opened another session, and land its pieces
 * or repaired copy there.
 */
export function refuseDemoJobDuringRescan(path) {
  if (!rescans) return false;
  showToast(STRINGS.WORKSPACE.demoJobWhileRescanRefused(fileNameOf(path)), 'warning', 8000);
  return true;
}

/** The demo at `from` was pointed at `to` (an identical copy, Locate…): its
 *  jobs go with it, since what they write still comes back to its row. */
export function renameDemoJobs(from, to) {
  const [old, now] = [pathKey(from), pathKey(to)];
  running.forEach((j) => {
    if (j.key !== old) return;
    j.key = now;
    j.path = to;
  });
  tellWatchers();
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

/** Whether a job that repairs `demo` runs: a Repair, Add its repair (#1735) or
 *  a Repair & Split, through the scan of what it saved. */
export function isRepairJobRunning(demo) {
  return isDemoJobRunning(demo, DEMO_JOB.REPAIR) || isDemoJobRunning(demo, DEMO_JOB.REPAIR_SPLIT);
}

/** The toast refusing to remove `busy` (each with a job running). */
export function busyRemoveText(busy) {
  const W = STRINGS.WORKSPACE;
  if (busy.length === 1) {
    const [demo] = busy;
    const name = demo.name || demo.path;
    return demoJobOf(demo) === DEMO_JOB.SPLIT ? W.removeWhileSplitRefused(name) : W.removeWhileRepairRefused(name);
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

/** The toast refusing to open another project or start a New Session while
 *  `jobs` (each `{ key, path, kind }`, as `running` holds them) run: a demo
 *  with two jobs is one demo, named by its first. */
function busyProjectText(jobs) {
  const W = STRINGS.WORKSPACE;
  const firsts = jobs.filter((j, i) => jobs.findIndex((o) => o.key === j.key) === i);
  if (firsts.length === 1) {
    const [{ path, kind }] = firsts;
    const name = fileNameOf(path);
    if (kind === DEMO_JOB.REPAIR_SPLIT) return W.projectWhileRepairSplitRefused(name);
    return kind === DEMO_JOB.REPAIR ? W.projectWhileRepairRefused(name) : W.projectWhileSplitRefused(name);
  }
  return W.projectWhileJobsRefused(firsts.length);
}

/**
 * While any Split or Repair runs, or a Split all or Repair all run is under
 * way, says so with a warning toast and returns true for the caller to stop;
 * otherwise returns false and does nothing (#2262). A job running names its
 * demo; between two demos of a run, the run is named. A job that ends after
 * another project was opened (or a New Session started) would scan its
 * pieces or repaired copy into that project and carry the old project's
 * highlight work onto them, so nothing replaces the project until every job
 * has ended. Ask it right before the project is replaced, and again after
 * any prompt or picker the replace awaits, since Split all or Repair all may
 * start a job meanwhile.
 */
export function refuseDuringDemoJobs() {
  const W = STRINGS.WORKSPACE;
  if (running.length) showToast(busyProjectText(running), 'warning', 8000);
  else if (runs.length) {
    const text = runs[0].kind === DEMO_JOB.REPAIR ? W.projectWhileRepairAllRefused : W.projectWhileSplitAllRefused;
    showToast(text, 'warning', 8000);
  } else return false;
  return true;
}
