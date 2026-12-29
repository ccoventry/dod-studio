// set_aside_work.js
// Puts what a rescan, a split or a repair matched onto the new highlights:
// the demo's own work as it was (split_carry.js), and work set aside earlier
// (set_aside.js) that finds a highlight with newer work on it, which only
// fills in what that lacks, as between two copies (covered_demo_work.js).

import { applyCarriedWork } from './split_carry.js';
import { carryPick } from './capture_pick.js';
import { dispatches } from './capture_pane_logic.js';
import { moveWork, moveWorkOverSaved } from './covered_demo_work.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { isRangeModified, streakUid } from './take_index.js';

/** Whether `streak`'s Kill Range says anything: the user edited it, or a clip
 *  was captured with it. Every kill, untouched, doesn't. */
function rangeCounts(streak) {
  return isRangeModified(streak) || streak.status === HIGHLIGHT_STATUS.CAPTURED || streak.status === HIGHLIGHT_STATUS.RENDERED;
}

const everyKill = (streak) => ({ start_index: 0, end_index: Math.max((streak.kills || []).length - 1, 0) });

/** `from` with its Kill Range in `to`'s kill numbers, for moveWork. */
function inKillsOf(to, { from, start_index, end_index }) {
  return { ...from, kills: to.kills || [], ...(rangeCounts(from) ? { start_index, end_index } : everyKill(to)) };
}

/**
 * Applies `result` (matchRescanHighlights' or matchSplitHighlights') for the
 * highlights of `original`. Returns old uid -> new uid for the take index.
 * `isSaved(to)`: its marks were only just brought in from the saved ones, and
 * give way to the first work that meets them. Each of `result.joined` gets
 * moveWork's `behind`, `overruled` and `gaveWay`, for the activity log. Callers
 * redraw both lists' highlights.
 */
export function applyMatchedWork(original, result, { isSaved = () => false } = {}) {
  const renames = applyCarriedWork(original, result.carried);
  // The clip being captured alone goes on as its new highlight (Repair first), and
  // so do those a running batch captures.
  [...result.carried, ...result.joined, ...(result.pick || [])].forEach(({ from, to }) => {
    carryPick(from, to);
    dispatches.follow(from, to);
  });
  // Newer work on a highlight the damaged scan had cut short: its "every
  // kill" is fewer than there are now, and must not keep the older range out.
  const joinedOnto = new Set(result.joined.map((j) => j.to));
  result.carried.filter((c) => joinedOnto.has(c.to) && !rangeCounts(c.from)).forEach((c) => Object.assign(c.to, everyKill(c.to)));
  const met = new Set(result.carried.map((c) => c.to));
  result.joined.forEach((entry) => {
    const move = !met.has(entry.to) && isSaved(entry.to) ? moveWorkOverSaved : moveWork;
    met.add(entry.to);
    const { behind, overruled, gaveWay = null } = move(inKillsOf(entry.to, entry), entry.to, 0);
    Object.assign(entry, { behind, overruled, gaveWay });
    renames.set(streakUid(original.path, entry.from), streakUid(entry.piece.path, entry.to));
  });
  return renames;
}
