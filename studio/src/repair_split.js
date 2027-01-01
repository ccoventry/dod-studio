// repair_split.js
// Repair & Split (#15) for a demo both damaged partway and recorded over more
// than one map: a split can't read past the damage, so the demo is repaired
// first (demo_repair_manager.rs, <name>_repaired.dem beside it) and the
// repaired demo split with the existing split (split_demo_auto, every map of a
// minute or more). One job, one bar: the repair's share, then the split's,
// with a line saying which step it is on. The _repaired.dem is kept, as a
// Repair alone keeps it. Used by the Demo Auditor's Damaged Demos tab, the
// Master Queue's row and the Demo Analyzer's notice.

import { listen } from '@tauri-apps/api/event';
import { repairDemo, splitDemoAuto } from './ipc_bridge.js';
import { repairProgressView, repairSplitDidText } from './repair_view.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';
import { splitStatus } from './split_status.js';
import { splitProgressView } from './split_progress.js';
import { SHORT_MAP_SECONDS } from './split_pane.js';
import { alreadySentence, cutShortSentence, leftOutSentence, splitPieces } from './split_left_out.js';
import { fileNameOf, samePath } from './path_display.js';
import { STRINGS } from './strings.js';

/** The repair's share of the bar, in percent; the split fills the rest. */
export const REPAIR_SHARE = 50;

/** The bar's view `{ pct, text }` for a repair's RepairProgress `p`. Pure. */
export function repairStepView(p) {
  const view = repairProgressView(p);
  return { pct: Math.round((view.pct * REPAIR_SHARE) / 100), text: STRINGS.REPAIR.repairSplitRepairing(view.text) };
}

/** The bar's view for the split's SplitProgress `p`. Pure. */
export function splitStepView(p) {
  const view = splitProgressView(p);
  return {
    pct: Math.round(REPAIR_SHARE + (view.pct * (100 - REPAIR_SHARE)) / 100),
    text: STRINGS.REPAIR.repairSplitSplitting(view.text),
  };
}

/** Runs `job` with `on(payload)` fed every `event` whose `path` is `path`. */
async function withProgress(event, path, on, job) {
  const unlisten = await listen(event, (e) => {
    if (samePath(e.payload?.path || '', path)) on(e.payload.progress);
  }).catch(() => () => {});
  try {
    return await job();
  } finally {
    unlisten();
  }
}

/**
 * Repairs the demo at `path`, then splits the repair. `update({ pct, text })`
 * follows both. Resolves `{ result, written, already, cutShort, leftOut }`: the
 * RepairResult; the split's pieces in map order, those it wrote and any
 * already there from an earlier split (splitPieces), or null when the
 * repair saved nothing (then nothing was split); the pieces already there;
 * the cut-short files it wrote again; and the maps the split left out as
 * under a minute (#2368). A "not damaged" verdict is remembered
 * (repair_status.js), so the demo is no longer offered Repair, and "Already
 * split" is asked anew once the split ends (split_status.js). Throws when
 * either step fails outright; a repair that throws is remembered as failed
 * (#1974).
 */
export async function repairThenSplit(path, update = () => {}) {
  update(repairStepView(null));
  const result = await withProgress('repair_progress', path, (p) => update(repairStepView(p)), () => repairDemo(path))
    .catch((err) => {
      noteRepairFailed(path, err);
      throw err;
    });
  noteRepairResult(path, result);
  if (result.verdict !== 'repaired') return { result, written: null, already: [], cutShort: [], leftOut: [] };
  update(splitStepView({ fraction: 0, stage: 'reading' }));
  const done = await withProgress('split_progress', result.written, (p) => update(splitStepView(p)),
    () => splitDemoAuto(result.written, SHORT_MAP_SECONDS))
    // Told also when it failed or was cancelled: some maps may be split.
    .finally(() => splitStatus.forget(path));
  return {
    result,
    written: splitPieces(done),
    already: done.already || [],
    cutShort: done.cut_short || [],
    leftOut: done.left_out || [],
  };
}

/** What a Repair & Split came to, for its toast or row: what the repair did
 *  (repairSplitDidText), the demo's pieces (`written`, as repairThenSplit gives them), any that
 *  were already there, any cut-short file written again, and any map left
 *  out, named (#2368). Pure. */
export function repairSplitDoneText(result, written, leftOut, already = [], cutShort = []) {
  return STRINGS.REPAIR.repairSplitDone(repairSplitDidText(result), written.map((w) => fileNameOf(w.path)))
    + alreadySentence(already) + cutShortSentence(cutShort) + leftOutSentence(leftOut, fileNameOf(result.written));
}
