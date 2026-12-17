// cut_off_demos.js
// Demos cut off before their end (#1983): an interrupted copy, or a game that
// crashed while recording. The game writes a demo's directory last, so such
// a file has none. `viewdemo` plays it all the same, up to the cut (what
// Studio's capture, preview and review and the game's Load Demo window
// run); only the console's `playdemo` refuses it ("Error: Corrupt demo
// file.", docs/goldsrc_hw_dll_survey.md §14.2). Before a capture batch or a
// Launch Preview starts on one, Studio offers to repair it first or start
// anyway (warn, don't restrict). Repair tries to write a new directory after
// the last whole frame, and can still fail (#2008, #2059), so a demo it
// can't repair is played as it is (native's demos_without_directory and
// demo_repairable).

import { cancelDemoRepair, demosWithoutDirectory, logFrontendEvent } from './ipc_bridge.js';
import { themedConfirm } from './themed_confirm.js';
import { runRepairJob } from './queue_repair_hint.js';
import { fileNameOf, samePath } from './path_display.js';
import { durationTextMs } from './time_format.js';
import { STRINGS } from './strings.js';

// What Repair first runs on a queue entry: `(demo) => repaired demo entry |
// true (its copy not added) | false (not repaired)`. Without it, Repair first
// is not offered.
let repairQueued = null;

/** Sets what Repair first runs on a queue entry (#1983): the queue row's
 *  `repair(demo, update)` (queue_repair.js's repairQueuedDemo), run as that
 *  path's one repair job (queue_repair_hint.js), so the row's and Highlight
 *  Details' bars show it and their Repair cannot start a second one; a job
 *  already running for the path is waited on, not started again. */
export function setCutOffRepair(repair) {
  repairQueued = repair ? (demo) => runRepairJob(demo, repair) : null;
}

// The Repair first under way, `{ cancelled, path }` (`path` the demo it is
// repairing), or null. Three cut-off demos took 33 s to repair and scan
// (#1983), so the Capture footer's Cancel stops it.
let running = null;

/** Stops the Repair first under way: the repair running now is cancelled
 *  (`cancel(path)`, native's cancel_demo_repair: nothing is written) and no
 *  further demo is repaired; the batch or preview then does not start.
 *  False when none is under way. */
export function cancelCutOffRepairs(cancel = cancelDemoRepair) {
  if (!running || running.cancelled) return false;
  running.cancelled = true;
  if (running.path) {
    cancel(running.path).catch(() => {
      // ipc_bridge logs the failed call; that repair then runs to its end,
      // and `cancelled` still stops the next one and the batch.
    });
  }
  return true;
}

/** How many of `demo`'s highlights are picked. */
const pickedCount = (demo) => (demo?.streaks || []).filter((s) => s.selected === true).length;

/**
 * What Repair first left out of a batch (#1983): for each demo of `before`
 * (the picked demos before it) with picked highlights, the demo now in
 * `after` (the queue read again) under its own path or, when `repaired` maps
 * it to a copy, the copy's. `[{ name, missing, count }]`: `missing` when
 * neither is in the queue (a copy whose scan failed or was cancelled, a
 * repair whose scan or carry threw), else `count` picked highlights fewer
 * than before (work that did not carry). Empty when nothing was lost. Pure.
 */
export function picksLostByRepair(before, after, repaired) {
  const lost = [];
  for (const demo of before || []) {
    const had = pickedCount(demo);
    if (had === 0) continue;
    const copy = repaired?.get(demo.path);
    const now = (after || []).find((d) => samePath(d.path, demo.path))
      || (copy && (after || []).find((d) => samePath(d.path, copy.path)));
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

/** The paths of `paths` cut off before their end, each once; an empty list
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

/** Repairs the queue entries of `found` one at a time (each shows its own
 *  bar in the queue and logs its own lines), calling `onRepair(done,
 *  total)` before each. Resolves to a Map from each repaired path to the
 *  queue entry of its repaired copy (null when the scan did not add it, or
 *  threw: a repair throws only after it wrote the copy and took the
 *  original's row out); the ones not repaired are logged and played as they
 *  are. */
async function repairEach(found, demos, { preview, repair, log, onRepair, now }) {
  const R = STRINGS.REPAIR;
  const started = now();
  const repaired = new Map();
  const notRepaired = [];
  const run = { cancelled: false, path: null };
  running = run;
  try {
    for (const [i, path] of found.entries()) {
      if (run.cancelled) break;
      onRepair(i, found.length);
      run.path = path;
      const demo = (demos || []).find((d) => samePath(d.path, path));
      // A throw was logged by the repair job (runRepairJob).
      const copy = demo ? await repair(demo).catch(() => null) : false;
      if (copy === false) notRepaired.push(fileNameOf(path));
      else repaired.set(path, typeof copy === 'object' ? copy : null);
    }
  } finally {
    running = null;
  }
  const elapsed = durationTextMs(now() - started);
  if (run.cancelled) {
    log(R.cutOffRepairsCancelledLog(preview, repaired.size, found.length, elapsed));
    return { repaired, cancelled: true };
  }
  if (notRepaired.length > 0) log(R.cutOffNotRepairedLog(preview, notRepaired));
  log(R.cutOffRepairsEndedLog(preview, repaired.size, found.length, elapsed));
  return { repaired, cancelled: false };
}

/**
 * Before a capture batch (or, with `preview`, a Launch Preview) plays
 * `paths`: when any was cut off before its end, offers Repair first or Start
 * anyway. `demos`: the queue entries of `paths`, which Repair first repairs.
 * `onRepair(done, total)`: the caller's progress line while it repairs.
 * Resolves `{ go, repaired, tried, cancelled }`: `go` false on Cancel, and
 * when Repair first was cancelled (`cancelled`, cancelCutOffRepairs);
 * `repaired` maps each path repaired to the queue entry of its repaired
 * copy, which the queue holds in its place now (null when the copy is not
 * in it); `tried` true when Repair first ran, so the queue may have changed.
 * Every answer is logged.
 */
export async function confirmCutOffDemos(paths, { preview = false, demos, onRepair = () => {}, find = demosWithoutDirectory, confirm = themedConfirm, log = logFrontendEvent, repair = repairQueued, now = () => Date.now() } = {}) {
  const none = { go: true, repaired: new Map() };
  const found = await cutOff(paths, find, log, preview ? 'preview' : 'batch');
  if (found.length === 0) return none;
  const R = STRINGS.REPAIR;
  const names = found.map((p) => fileNameOf(p));
  const choices = [
    ...(repair ? [{ id: 'repair', label: R.CUT_OFF_REPAIR_FIRST }] : []),
    { id: 'anyway', label: preview ? R.CUT_OFF_LAUNCH_ANYWAY : R.CUT_OFF_START_ANYWAY },
  ];
  const answer = await confirm(preview ? R.CUT_OFF_PREVIEW_MESSAGE : R.cutOffBatchMessage(found.length), {
    title: preview ? R.CUT_OFF_PREVIEW_TITLE : R.cutOffBatchTitle(found.length),
    choices,
    details: names.map((name) => ({ primary: name, secondary: R.CUT_OFF_DETAIL })),
  });
  log(R.cutOffAskedLog(preview, names, answer));
  if (answer === 'anyway') return none;
  if (answer !== 'repair') return { go: false, repaired: new Map() };
  const { repaired, cancelled } = await repairEach(found, demos, { preview, repair, log, onRepair, now });
  return { go: !cancelled, tried: true, cancelled, repaired };
}
