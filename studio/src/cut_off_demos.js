// cut_off_demos.js
// Demos cut off before their end (#1983): an interrupted copy, or a game that
// crashed while recording. The game writes a demo's directory last, so such
// a file has none, and the game plays none of it ("Error: Corrupt demo
// file.", or a load of 0 packets), however much of the recording is there.
// The analyzer still reads it, so its highlights are listed. Before a capture
// batch or a Launch Preview starts on one, Studio asks; a review leaves it
// out and says so. Repair writes a new directory after the last whole frame
// (native's demos_without_directory and demo_repairable).

import { demosWithoutDirectory, logFrontendEvent } from './ipc_bridge.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** The paths of `paths` cut off before their end, each once; an empty list
 *  when there are none or the check itself fails, which never blocks a
 *  launch (a file that is gone is the missing-demo check's). */
async function cutOff(paths, find) {
  const asked = [...new Set((paths || []).filter(Boolean))];
  if (asked.length === 0) return [];
  try {
    const found = await find(asked);
    return Array.isArray(found) ? found : [];
  } catch {
    return [];
  }
}

/**
 * Before a capture batch (or, with `preview`, a Launch Preview) plays
 * `paths`: when any was cut off before its end, asks whether to start
 * anyway. Resolves true to go ahead: none was, the check failed, or the
 * user chose to anyway. The answer is logged.
 */
export async function confirmCutOffDemos(paths, { preview = false, find = demosWithoutDirectory, confirm = themedConfirm, log = logFrontendEvent } = {}) {
  const found = await cutOff(paths, find);
  if (found.length === 0) return true;
  const R = STRINGS.REPAIR;
  const names = found.map((p) => fileNameOf(p));
  const goAhead = await confirm(preview ? R.CUT_OFF_PREVIEW_MESSAGE : R.cutOffBatchMessage(found.length), {
    title: preview ? R.CUT_OFF_PREVIEW_TITLE : R.cutOffBatchTitle(found.length),
    confirmLabel: preview ? R.CUT_OFF_PREVIEW_ANYWAY : R.CUT_OFF_START_ANYWAY,
    details: names.map((name) => ({ primary: name, secondary: R.CUT_OFF_DETAIL })),
  });
  log(R.cutOffAskedLog(preview ? 'a preview' : 'a capture batch', names, goAhead === true));
  return goAhead === true;
}

/**
 * Before a review sends its list: the demos of `paths` cut off before their
 * end, which the review leaves out, said in a toast and the activity log.
 * Resolves to their paths, an empty set when there are none or the check
 * failed.
 */
export async function leaveCutOffOutOfReview(paths, { find = demosWithoutDirectory, toast = showToast, log = logFrontendEvent } = {}) {
  const found = await cutOff(paths, find);
  if (found.length === 0) return new Set();
  const line = STRINGS.REPAIR.cutOffReviewLeftOut(found.map((p) => fileNameOf(p)));
  log(line);
  toast(line, 'warning', 12000);
  return new Set(found);
}
