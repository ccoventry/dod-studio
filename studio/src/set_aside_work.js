// set_aside_work.js
// Puts what a rescan, a split or a repair matched onto the new highlights:
// the demo's own work as it was (split_carry.js), and work set aside earlier
// (set_aside.js) that finds a highlight with newer work on it, which only
// fills in what that lacks, as between two copies (covered_demo_work.js).

import { applyCarriedWork } from './split_carry.js';
import { moveWork } from './covered_demo_work.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { isRangeModified, streakUid } from './take_index.js';

/** `from` with its Kill Range in `to`'s kill numbers, for moveWork. A range
 *  that is every kill, with no clip captured of it, says nothing: it stays
 *  every kill of `to`. */
function inKillsOf(to, { from, start_index, end_index }) {
  const kills = to.kills || [];
  const hasClip = from.status === HIGHLIGHT_STATUS.CAPTURED || from.status === HIGHLIGHT_STATUS.RENDERED;
  const range = isRangeModified(from) || hasClip
    ? { start_index, end_index } : { start_index: 0, end_index: Math.max(kills.length - 1, 0) };
  return { ...from, kills, ...range };
}

/**
 * Applies `result` (matchRescanHighlights' or matchSplitHighlights') for the
 * highlights of `original`. Returns old uid -> new uid for the take index.
 * Each of `result.joined` gets `behind`, the parts the newer work kept out,
 * for the activity log. Callers redraw both lists' highlights.
 */
export function applyMatchedWork(original, result) {
  const renames = applyCarriedWork(original, result.carried);
  result.joined.forEach((entry) => {
    entry.behind = moveWork(inKillsOf(entry.to, entry), entry.to, 0).behind;
    renames.set(streakUid(original.path, entry.from), streakUid(entry.piece.path, entry.to));
  });
  return renames;
}
