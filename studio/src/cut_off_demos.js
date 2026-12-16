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

import { demosWithoutDirectory, logFrontendEvent } from './ipc_bridge.js';
import { themedConfirm } from './themed_confirm.js';
import { fileNameOf, samePath } from './path_display.js';
import { durationTextMs } from './time_format.js';
import { STRINGS } from './strings.js';

// queue_repair.js's repairQueuedDemo, set by main.js: `(demo) => repaired
// demo entry | false`. Without it, Repair first is not offered.
let repairQueued = null;

/** Sets what Repair first runs on a queue entry (#1983). */
export function setCutOffRepair(repair) {
  repairQueued = repair;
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
 *  queue entry of its repaired copy (null when the scan did not add it);
 *  the ones not repaired are logged and played as they are. */
async function repairEach(found, demos, { preview, repair, log, onRepair, now }) {
  const R = STRINGS.REPAIR;
  const started = now();
  const repaired = new Map();
  const notRepaired = [];
  for (const [i, path] of found.entries()) {
    onRepair(i, found.length);
    const demo = (demos || []).find((d) => samePath(d.path, path));
    const copy = demo ? await repair(demo).catch(() => false) : false;
    if (copy) repaired.set(path, typeof copy === 'object' ? copy : null);
    else notRepaired.push(fileNameOf(path));
  }
  if (notRepaired.length > 0) log(R.cutOffNotRepairedLog(preview, notRepaired));
  log(R.cutOffRepairsEndedLog(preview, repaired.size, found.length, durationTextMs(now() - started)));
  return repaired;
}

/**
 * Before a capture batch (or, with `preview`, a Launch Preview) plays
 * `paths`: when any was cut off before its end, offers Repair first or Start
 * anyway. `demos`: the queue entries of `paths`, which Repair first repairs.
 * `onRepair(done, total)`: the caller's progress line while it repairs.
 * Resolves `{ go, repaired }`: `go` false on Cancel; `repaired` maps each
 * path repaired to the queue entry of its repaired copy, which the queue
 * holds in its place now. Every answer is logged.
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
  return { go: true, repaired: await repairEach(found, demos, { preview, repair, log, onRepair, now }) };
}
