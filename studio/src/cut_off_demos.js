// cut_off_demos.js
// Demos cut off before their end (#1983): an interrupted copy, or a game that
// crashed while recording. The game writes a demo's directory last, so such
// a file has none. Studio's `viewdemo` plays it all the same, up to the cut
// (its capture, preview and review, and the game's Load Demo window in a
// game it started); the stock game's only as a session's first demo (the
// hook's demo_directory_reset), and the console's `playdemo` refuses it
// ("Error: Corrupt demo file.", docs/goldsrc_hw_dll_survey.md §14.2). Before a capture batch or a
// Launch Preview starts on one, Studio offers to repair it first or start
// anyway (warn, don't restrict). Repair tries to write a new directory after
// the last whole frame, and can still fail or be refused (#2297), so a demo it
// can't repair is played as it is (native's demos_without_directory and
// demo_repairable).
//
// The same offer covers a demo whose recorder's connection stalled so long
// that `viewdemo` stops there (#2297): the scan finds it (`stall_stop_secs`),
// the hook plays it through in a game Studio started (demo_old_updates), and
// Repair writes a copy that plays anywhere.

import { cancelDemoRepair, demosWithoutDirectory, logFrontendEvent } from './ipc_bridge.js';
import { themedConfirm } from './themed_confirm.js';
import { repairEndedSince, repairJobFor, repairJobsEnded, runRepairJob } from './queue_repair_hint.js';
import { ALREADY_REPAIRING, leftUnrepaired } from './repair_error.js';
import { isStalledDemo } from './repair_view.js';
import { fileNameOf, samePath } from './path_display.js';
import { clockFloor, durationTextMs } from './time_format.js';
import { STRINGS } from './strings.js';
import { isPicked } from './capture_pick.js';

// What Repair first runs on a queue entry: `(demo) => repaired demo entry |
// true (its copy not added) | false (not repaired)`. Without it, Repair first
// is not offered.
let repairQueued = null;

/** Sets what Repair first runs on a queue entry (#1983): the queue row's
 *  `repair(demo, update)` (queue_repair.js's repairQueuedDemo), run as that
 *  path's one repair job (queue_repair_hint.js), so the row's and Highlight
 *  Details' bars show it and their Repair cannot start a second one; a job
 *  already running for the path is waited on, not started again
 *  (repairEach, which asks repairJobFor first). */
export function setCutOffRepair(repair) {
  repairQueued = repair ? (demo) => runRepairJob(demo, repair) : null;
}

// Every Repair first under way, `{ preview, cancelled, path, stopWaiting }`:
// `path` the demo whose repair it started and runs now, `stopWaiting` ends
// its wait on a repair the row started. Three cut-off demos took 33 s to
// repair and scan (#1983), so the Capture footer's Cancel stops a batch's.
// A preview's and a batch's can run at once, so each keeps its own entry.
const runs = new Set();

/** Stops a capture batch's Repair first under way: a repair it started is
 *  cancelled (`cancel(path)`, native's cancel_demo_repair: nothing is
 *  written), a repair the user started from the row is only no longer waited
 *  on (it goes on), and no further demo is repaired; the batch then does not
 *  start. A preview's Repair first is not the batch's and is left alone.
 *  False when none is under way. */
export function cancelCutOffRepairs(cancel = cancelDemoRepair) {
  const live = [...runs].filter((run) => !run.preview && !run.cancelled);
  for (const run of live) {
    run.cancelled = true;
    run.stopWaiting?.();
    if (run.path) {
      cancel(run.path).catch(() => {
        // ipc_bridge logs the failed call; that repair then runs to its end,
        // and `cancelled` still stops the next one and the batch.
      });
    }
  }
  return live.length > 0;
}

/** How many of Repair first's copies the queue holds: `repaired` maps a
 *  path to null when its copy's scan did not add it. */
export function copiesInQueue(repaired) {
  return [...(repaired?.values() || [])].filter(Boolean).length;
}

/** How many of `demo`'s highlights are picked. */
const pickedCount = (demo) => (demo?.streaks || []).filter(isPicked).length;

/**
 * What Repair first left out of a batch (#1983): for each demo of `before`
 * (the picked demos before it) with picked highlights, the demo now in
 * `after` (the queue read again): its copy's, when `repaired` maps it to
 * one, else its own. `[{ name, missing, count }]`: `missing` when it was
 * repaired but its copy is not in the queue (the copy's scan failed or was
 * cancelled, or the repair's scan or carry threw: the original's row stays
 * then, #1735, still cut off, so the batch does not start on it, as a
 * Launch Preview does not), or neither is there; else `count` picked
 * highlights fewer than before (work that did not carry). Only the demos `repaired` holds are
 * compared: the queue stays editable while Repair first runs, and a pick
 * taken off another demo meanwhile is the user's, not the repair's. Empty
 * when nothing was lost. Pure.
 */
export function picksLostByRepair(before, after, repaired) {
  const lost = [];
  for (const demo of before || []) {
    if (!repaired?.has(demo.path)) continue;
    const had = pickedCount(demo);
    if (had === 0) continue;
    const copy = repaired?.get(demo.path);
    const now = copy && (after || []).find((d) => samePath(d.path, copy.path));
    const name = fileNameOf(demo.path);
    if (!now) lost.push({ name, missing: true, count: had });
    else if (pickedCount(now) < had) lost.push({ name, missing: false, count: had - pickedCount(now) });
  }
  return lost;
}

/**
 * The demo a Launch Preview plays after the cut-off ask (#1983): the
 * repaired copy's queue entry when Repair first made one, `demo` itself when
 * it was not repaired, and null when it was repaired but its copy is not in
 * the queue (its scan failed or was cancelled), when nothing should launch.
 * Pure.
 */
export function demoToPreview(demo, cut) {
  if (!cut?.repaired?.has(demo.path)) return demo;
  return cut.repaired.get(demo.path) || null;
}

/** The line a batch (or, with `preview`, a Launch Preview) stops with
 *  after `cut` (confirmCutOffDemos' result) was cancelled, waited on a
 *  row's Repair & Split, or met a repair it can't wait on, else null. A cancel
 *  counts only the copies the queue holds. */
export function cutOffStopLine(cut, preview) {
  if (cut?.cancelled) return STRINGS.REPAIR.cutOffRepairsCancelled(copiesInQueue(cut.repaired));
  // With both, each demo is named: the user has something to do for either.
  const lines = [];
  if (cut?.split?.length) lines.push(STRINGS.REPAIR.cutOffSplitWhileWaiting(cut.split, preview));
  if (cut?.elsewhere?.length) lines.push(STRINGS.REPAIR.cutOffRepairedElsewhere(cut.elsewhere, preview));
  return lines.length ? lines.join(' ') : null;
}

/** The demos of `paths` cut off before their end, each once, `[{ path,
 *  missing_end }]` (demosWithoutDirectory); an empty list
 *  when there are none or the check itself fails, which never blocks a
 *  launch (a file that is gone is the missing-demo check's) but is logged as
 *  not run before `kind` ('batch' or 'preview'). */
async function cutOff(paths, find, log, kind) {
  const asked = [...new Set((paths || []).filter(Boolean))];
  if (asked.length === 0) return [];
  try {
    const found = await find(asked);
    return Array.isArray(found) ? found : [];
  } catch (err) {
    log(STRINGS.REPAIR.cutOffCheckFailedLog(kind, err?.message || String(err)));
    return [];
  }
}

/** The demos of `demos` among `paths` that a connection stall stops outside
 *  DoD Studio (#2297): `[{ path, clock }]`, `clock` where. One that is damaged
 *  too, or in `cut` (cut off before its end), is not listed: it is offered
 *  the repair of its damage, which puts the stall right as well. Pure. */
export function stalledAmong(paths, demos, cut = []) {
  return (demos || [])
    .filter((d) => isStalledDemo(d)
      && (paths || []).some((p) => p && samePath(p, d.path)) && !cut.some((p) => samePath(p, d.path)))
    .map((d) => ({ path: d.path, clock: clockFloor(d.stall_stop_secs) }));
}

/** What a wait on the row's repair resolves to when Cancel stops it. */
const STOPPED = Symbol('stopped');

/** Waits on the repair job the row started for `path` (`job`, repairJobFor)
 *  until it ends or Cancel stops the wait (`run.stopWaiting`); the job
 *  itself is the user's and goes on. Resolves to what it resolved to (null
 *  when it threw: runRepairJob logged it) or STOPPED. */
function waitOnRowJob(run, job) {
  const stopped = new Promise((resolve) => { run.stopWaiting = () => resolve(STOPPED); });
  return Promise.race([job.promise.catch(() => null), stopped]).finally(() => { run.stopWaiting = null; });
}

/** Repairs the queue entries of `found` one at a time (each shows its own
 *  bar in the queue and logs its own lines), calling `onRepair(done,
 *  total)` before each. A repair the row already runs for a path is waited
 *  on, not started again; when that is a Repair & Split, the demo is now its
 *  pieces and is listed in `split`. A repair started elsewhere (the Demo
 *  Analyzer, the Damaged Demos tab, the game's damaged-demo notice) is no such
 *  job, so its demo is listed in `elsewhere`. Resolves to `{ repaired, split,
 *  elsewhere, cancelled }`: `repaired` a Map from each repaired path to the queue entry
 *  of its repaired copy (null when it is not in the queue: its scan was
 *  cancelled or failed, or the job threw after it wrote the copy, and the
 *  original's row stays, still cut off, queue_swap.js); the ones not
 *  repaired are logged and played as they are. */
async function repairEach(found, demos, { preview, repair, log, onRepair, now, endedSince, stalled }) {
  const R = STRINGS.REPAIR;
  const started = now();
  const repaired = new Map();
  const notRepaired = [];
  const split = [];
  const elsewhere = [];
  const run = { preview, cancelled: false, path: null, stopWaiting: null };
  runs.add(run);
  try {
    for (const [i, path] of found.entries()) {
      if (run.cancelled) break;
      onRepair(i, found.length);
      const name = fileNameOf(path);
      const demo = (demos || []).find((d) => samePath(d.path, path));
      const rowJob = demo ? repairJobFor(path) : null;
      // A row job (Repair all's too) that ended after the ask opened: its
      // result stands, as a waited-on job's does (#2046). Not one turned away
      // for a repair elsewhere: that one can be over by now, so it is tried again.
      const last = demo && !rowJob ? endedSince(path) : null;
      const ended = last?.result === ALREADY_REPAIRING ? null : last;
      let copy;
      if (rowJob || ended) {
        copy = rowJob ? await waitOnRowJob(run, rowJob) : ended.result;
        if (copy === STOPPED) {
          log(R.cutOffWaitStoppedLog(preview, name));
          break;
        }
        // null: the job threw (runRepairJob logged it), so nothing was split.
        if ((rowJob || ended).kind === 'repairSplit' && !leftUnrepaired(copy) && copy !== null) {
          split.push(name);
          continue;
        }
      } else {
        // `path` only while this run's own repair runs: Cancel stops it.
        run.path = demo ? path : null;
        // A throw was logged by the repair job (runRepairJob).
        copy = demo ? await repair(demo).catch(() => null) : false;
        run.path = null;
      }
      if (copy === ALREADY_REPAIRING) elsewhere.push(name);
      else if (leftUnrepaired(copy)) notRepaired.push(name);
      else repaired.set(path, typeof copy === 'object' ? copy : null);
    }
  } finally {
    runs.delete(run);
  }
  const elapsed = durationTextMs(now() - started);
  if (run.cancelled) {
    log(R.cutOffRepairsCancelledLog(preview, repaired.size, copiesInQueue(repaired), found.length, elapsed, stalled.length > 0));
    return { repaired, split, elsewhere, cancelled: true };
  }
  const stallNames = stalled.map(({ path }) => fileNameOf(path));
  const [stalls, cuts] = [true, false].map((want) => notRepaired.filter((name) => stallNames.includes(name) === want));
  if (cuts.length > 0) log(R.cutOffNotRepairedLog(preview, cuts));
  if (stalls.length > 0) log(R.stallNotRepairedLog(preview, stalls));
  // A split or a repair elsewhere stops it instead (confirmCutOffDemos logs that line).
  if (split.length === 0 && elsewhere.length === 0) log(R.cutOffRepairsEndedLog(preview, repaired.size, found.length, elapsed, stalled.length > 0));
  return { repaired, split, elsewhere, cancelled: false };
}

/**
 * Before a capture batch (or, with `preview`, a Launch Preview) plays
 * `paths`: when any was cut off before its end, or has a connection stall that
 * stops it outside DoD Studio (stalledAmong), offers Repair first or Start
 * anyway, once for all of them. `demos`: the queue entries of `paths`, which Repair first repairs.
 * `onRepair(done, total)`: the caller's progress line while it repairs.
 * Resolves `{ go, repaired, tried, cancelled, split, elsewhere }`: `go` false on
 * Cancel, when Repair first was cancelled (`cancelled`,
 * cancelCutOffRepairs), when a demo it waited on was repaired and split
 * from its row meanwhile (`split`, its names: the queue holds its pieces,
 * so the picks are the user's to check, and this is logged), and when one is
 * being repaired elsewhere (`elsewhere`, its names, logged too: played now it
 * would be the unrepaired original);
 * `repaired` maps each path repaired to the queue entry of its repaired
 * copy, which the queue holds in its place now (null when the copy is not
 * in it and the original's row stayed); `tried` true when Repair first ran,
 * so the queue may have changed.
 * Every answer is logged.
 */
export async function confirmCutOffDemos(paths, { preview = false, demos, onRepair = () => {}, find = demosWithoutDirectory, confirm = themedConfirm, log = logFrontendEvent, repair = repairQueued, now = () => Date.now(), jobsEnded = repairJobsEnded, endedSince = repairEndedSince } = {}) {
  const none = { go: true, repaired: new Map() };
  // A repair job that ends from here on, while the ask is open, counts.
  const since = jobsEnded();
  const cutOffDemos = await cutOff(paths, find, log, preview ? 'preview' : 'batch');
  const cut = cutOffDemos.map((d) => d.path);
  const stalled = stalledAmong(paths, demos, cut);
  const found = [...cut, ...stalled.map(({ path }) => path)];
  if (found.length === 0) return none;
  // Those a fuller copy existed of, which a new copy brings back.
  const missing = cutOffDemos.filter((d) => d.missing_end).length;
  const R = STRINGS.REPAIR;
  const offer = R.repairFirstOffer(cut.length, stalled.length, preview, missing);
  const choices = [
    ...(repair ? [{ id: 'repair', label: R.CUT_OFF_REPAIR_FIRST }] : []),
    { id: 'anyway', label: preview ? R.CUT_OFF_LAUNCH_ANYWAY : R.CUT_OFF_START_ANYWAY },
  ];
  const answer = await confirm(offer.message, {
    title: offer.title,
    choices,
    details: [
      ...cutOffDemos.map((d) => ({
        primary: fileNameOf(d.path),
        // One demo's message has said it already.
        secondary: d.missing_end && found.length > 1 ? R.CUT_OFF_DETAIL_MISSING : R.CUT_OFF_DETAIL,
      })),
      ...stalled.map(({ path, clock }) => ({ primary: fileNameOf(path), secondary: R.stallDetail(clock) })),
    ],
  });
  if (cut.length > 0) log(R.cutOffAskedLog(preview, cut.map((p) => fileNameOf(p)), answer));
  if (stalled.length > 0) log(R.stallAskedLog(preview, stalled.map(({ path, clock }) => ({ name: fileNameOf(path), clock })), answer));
  if (answer === 'anyway') return none;
  if (answer !== 'repair') return { go: false, repaired: new Map() };
  const { repaired, split, elsewhere, cancelled } = await repairEach(found, demos, {
    preview, repair, log, onRepair, now, endedSince: (path) => endedSince(path, since), stalled,
  });
  const result = { go: !cancelled, tried: true, cancelled, repaired, split, elsewhere };
  if (!cancelled && (split.length > 0 || elsewhere.length > 0)) {
    log(R.cutOffPicksLostLog(preview, cutOffStopLine(result, preview)));
    result.go = false;
  }
  return result;
}
