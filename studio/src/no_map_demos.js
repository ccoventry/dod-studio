// no_map_demos.js
// Damaged demos the game can't load (#2228). The scan lists every signon's
// map (`signon_maps`, #217); a damaged demo whose reading stopped before the
// first one holds no map the game can load. Sent to a capture batch, the game
// never finishes loading it, and the hook gives up on it only after three
// minutes (#2025), so the batch stalled about 4 minutes on it with nothing to
// show. Start Capture Batch leaves such a demo out instead, naming it in a
// toast and the activity log, and refuses when it leaves out every picked demo.
//
// Only a damaged demo is left out: there the empty list has a cause. A whole
// demo always starts with a signon, and one scanned before the list existed
// has none at all (`undefined`), which says nothing about the demo.

import { logFrontendEvent } from './ipc_bridge.js';
import { isDamagedDemo } from './repair_view.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** Whether `demo` is damaged before its first map, so the game can't load it. */
export function isDamagedWithNoMap(demo) {
  return isDamagedDemo(demo) && Array.isArray(demo.signon_maps) && demo.signon_maps.length === 0;
}

/** Review's leave-out: the paths of those of `demos` the game can't load, named in a warning toast. */
export function leaveOutOfReviewNoMap(demos, { toast = showToast } = {}) {
  const noMap = demos.filter(isDamagedWithNoMap);
  if (noMap.length > 0) toast(STRINGS.NO_MAP_DEMOS.leftOut(noMap.map((d) => d.name || d.path), 'review'), 'warning', 12000);
  return new Set(noMap.map((d) => d.path));
}

/**
 * Start Capture Batch's leave-out: `picked` (scanned demos with picked
 * highlights) less the ones the game can't load. When it leaves any out and
 * some demos remain, it names them in a warning toast, which toast.js logs
 * (#878); with none left the caller's refusal is the message, and as that
 * names no demo, it names them in the activity log instead. `named`: the
 * demos of an earlier pass, whose left-out ones are not named again (the
 * queue is read again after Repair first, #1983).
 * @returns {object[]} the demos the batch captures, in `picked`'s order.
 */
export function leaveOutDemosWithNoMap(picked, { toast = showToast, log = logFrontendEvent, named = [] } = {}) {
  const noMap = (picked || []).filter(isDamagedWithNoMap);
  if (!noMap.length) return picked || [];
  const kept = picked.filter((d) => !noMap.includes(d));
  const unnamed = noMap.filter((d) => !named.some((n) => n.path === d.path));
  if (!unnamed.length) return kept;
  const line = STRINGS.NO_MAP_DEMOS.leftOut(unnamed.map((d) => d.name || d.path));
  if (kept.length) toast(line, 'warning', 12000);
  else log(line);
  return kept;
}
