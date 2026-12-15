// cut_off_demos.js
// Demos cut off before their end (#1983): an interrupted copy, or a game that
// crashed while recording. The game writes a demo's directory last, so such
// a file has none, and the game plays none of it ("Error: Corrupt demo
// file.", or a load of 0 packets), however much of the recording is there.
// The analyzer still reads it, so its highlights are listed. Before a capture
// batch or a Launch Preview starts on one, Studio asks; a review leaves it
// out and says so. Repair tries to write a new directory after the last whole
// frame, and can still fail (#2058, #2008), so the texts offer it and say
// what is left when it can't (native's demos_without_directory and
// demo_repairable).
//
// A demo cut right on a frame edge and scanned before #1983 has no `damage`
// in the queue, so its row has no Damaged · Repair: the texts for it name
// only the Demo Auditor's Damaged Demos.

import { demosWithoutDirectory, logFrontendEvent } from './ipc_bridge.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** The paths of `paths` cut off before their end, each once; an empty list
 *  when there are none or the check itself fails, which never blocks a
 *  launch (a file that is gone is the missing-demo check's) but is logged as
 *  not run before `kind` ('batch', 'preview' or 'review'). */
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

/** Whether every path of `found` has Damaged · Repair on its queue row:
 *  its entry among `demos` has `damage` (queue_repair_hint.js shows the
 *  button for those). Without `demos` the caller has no queue to ask. */
function rowsOfferRepair(found, demos) {
  if (!Array.isArray(demos)) return true;
  const damaged = new Set(demos.filter((d) => d?.damage).map((d) => d.path));
  return found.every((p) => damaged.has(p));
}

/**
 * Before a capture batch (or, with `preview`, a Launch Preview) plays
 * `paths`: when any was cut off before its end, asks whether to start
 * anyway. `demos`: the queue entries of `paths`, so the ask names the row's
 * Repair only where it shows. Resolves true to go ahead: none was, the check
 * failed, or the user chose to anyway. The answer is logged.
 */
export async function confirmCutOffDemos(paths, { preview = false, demos, find = demosWithoutDirectory, confirm = themedConfirm, log = logFrontendEvent } = {}) {
  const found = await cutOff(paths, find, log, preview ? 'preview' : 'batch');
  if (found.length === 0) return true;
  const R = STRINGS.REPAIR;
  const names = found.map((p) => fileNameOf(p));
  const row = rowsOfferRepair(found, demos);
  const goAhead = await confirm(preview ? R.cutOffPreviewMessage(row) : R.cutOffBatchMessage(found.length, row), {
    title: preview ? R.CUT_OFF_PREVIEW_TITLE : R.cutOffBatchTitle(found.length),
    confirmLabel: preview ? R.CUT_OFF_PREVIEW_ANYWAY : R.CUT_OFF_START_ANYWAY,
    details: found.map((p, i) => ({
      primary: names[i],
      secondary: rowsOfferRepair([p], demos) ? R.CUT_OFF_DETAIL : R.CUT_OFF_DETAIL_NO_ROW,
    })),
  });
  log(R.cutOffAskedLog(preview, names, goAhead === true));
  return goAhead === true;
}

/**
 * Before a review sends its list: the demos of `paths` cut off before their
 * end, which the review leaves out, said in a toast and the activity log.
 * `demos`: the queue, so the toast names the row's Repair only where it
 * shows. Resolves to their paths, an empty set when there are none or the
 * check failed.
 */
export async function leaveCutOffOutOfReview(paths, { demos, find = demosWithoutDirectory, toast = showToast, log = logFrontendEvent } = {}) {
  const found = await cutOff(paths, find, log, 'review');
  if (found.length === 0) return new Set();
  const line = STRINGS.REPAIR.cutOffReviewLeftOut(found.map((p) => fileNameOf(p)), rowsOfferRepair(found, demos));
  log(line);
  toast(line, 'warning', 12000);
  return new Set(found);
}
