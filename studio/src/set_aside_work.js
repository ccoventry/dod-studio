// set_aside_work.js
// Puts what a rescan, a split or a repair matched onto the new highlights:
// the demo's own work as it was (split_carry.js), and work set aside earlier
// (set_aside.js) that finds a highlight with newer work on it, which only
// fills in what that lacks, as between two copies (covered_demo_work.js).

import { applyCarriedWork, samePlayer, sameKillGap } from './split_carry.js';
import { allHighlights } from './set_aside.js';
import { carryPick } from './capture_pick.js';
import { takesPlace } from './batch_highlights.js';
import { WORK, isVerified, moveWork, moveWorkOverSaved, moveWorkWinning } from './covered_demo_work.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { isRangeModified, streakUid } from './take_index.js';

/** Whether `streak`'s Kill Range says anything: the user edited it, or a clip
 *  was captured with it. Every kill, untouched, doesn't. */
function rangeCounts(streak) {
  return isRangeModified(streak) || streak.status === HIGHLIGHT_STATUS.CAPTURED || streak.status === HIGHLIGHT_STATUS.RENDERED;
}

const everyKill = (streak) => ({ start_index: 0, end_index: Math.max((streak.kills || []).length - 1, 0) });

/** How much later the kills of `from` come in the scan that has `to`, whose
 *  `start` to `end` are some or all of them; null when they don't line up. */
function laterBy(from, { to, start_index: start, end_index: end }) {
  const [old, now] = [from.kills || [], (to.kills || []).slice(start, end + 1)];
  if (now.length === 0) return null;
  for (let i = 0; i + now.length <= old.length; i += 1) {
    if (now.every((kill, k) => kill[2] === old[i + k][2] && sameKillGap(kill[1] - now[0][1], old[i + k][1] - old[i][1]))) return now[0][1] - old[i][1];
  }
  return null;
}

/** Whether a kill that `entry.to` has besides `entry.from`'s was in another
 *  highlight of `original`: two highlights that are one now. Those kills
 *  weren't hidden by damage, and the other highlight's Skip can be on them. */
function tookAnothersKills(original, entry) {
  const { from, to } = entry;
  const later = laterBy(from, entry);
  if (later === null) return true;
  const others = allHighlights(original).filter((s) => s !== from && samePlayer(s, from)).flatMap((s) => s.kills || []);
  const mine = (from.kills || []).map((kill) => kill[1]);
  return (to.kills || []).filter((kill) => !mine.some((time) => sameKillGap(kill[1] - later, time)))
    .some((kill) => others.some((other) => other[2] === kill[2] && sameKillGap(other[1] + later, kill[1])));
}

/** `from` with its Kill Range in `to`'s kill numbers, for moveWork. */
function inKillsOf(to, { from, start_index, end_index }) {
  return { ...from, kills: to.kills || [], ...(rangeCounts(from) ? { start_index, end_index } : everyKill(to)) };
}

/**
 * Applies `result` (matchRescanHighlights' or matchSplitHighlights') for the
 * highlights of `original`. Returns old uid -> new uid for the take index.
 * `isSaved(to)`: its marks were only just brought in from the saved ones, and
 * give way to the first work that meets them. `originalWins`: on a piece that
 * was in the queue already (`queued`, keepQueuedPieceWork), the original's work
 * wins over the piece's own (queue_marks_question.js). Each of `result.joined`
 * gets moveWork's `behind`, `overruled`, `clip`, `clipDiffers` and `gaveWay` (and
 * moveWorkWinning's `own`, with `originalWins` set), for the activity log. Callers redraw both
 * lists' highlights.
 */
export function applyMatchedWork(original, result, { isSaved = () => false, originalWins = false } = {}) {
  const renames = applyCarriedWork(original, result.carried);
  // The clip being captured alone goes on as its new highlight (Repair first),
  // and so do those a running batch was sent with.
  [...result.carried, ...result.joined, ...(result.pick || [])].forEach((entry) => {
    carryPick(entry.from, entry.to);
    takesPlace(entry);
  });
  // Work on a highlight the damaged scan had cut short: its "every kill" is
  // fewer than there are now, and must leave none of them out, nor keep an older
  // range out. Not kills that another highlight had, unless older work joins it.
  const joinedOnto = new Set(result.joined.map((j) => j.to));
  result.carried.filter((c) => !rangeCounts(c.from) && (joinedOnto.has(c.to) || !tookAnothersKills(original, c))).forEach((c) => Object.assign(c.to, everyKill(c.to)));
  const met = new Set(result.carried.map((c) => c.to));
  result.joined.forEach((entry) => {
    const wins = originalWins && entry.queued === true;
    const move = wins ? moveWorkWinning : !met.has(entry.to) && isSaved(entry.to) ? moveWorkOverSaved : moveWork;
    met.add(entry.to);
    const { behind, overruled, clip = null, clipDiffers = false, gaveWay = null, own = null } = move(inKillsOf(entry.to, entry), entry.to, 0);
    Object.assign(entry, { behind, overruled, clip, clipDiffers, gaveWay, originalWins: wins, own });
    renames.set(streakUid(original.path, entry.from), streakUid(entry.piece.path, entry.to));
  });
  return renames;
}

/** Those of `result.joined` on a piece that was in the queue already (`queued`)
 *  where the original and the piece each have work the other's would replace:
 *  a mark, Kill Range, clip name, status or tick. Not one where that is only
 *  a status a capture or render set on the piece: it stands whosever work wins,
 *  so there is nothing to choose. Changes nothing. */
export function differingQueuedWork(result) {
  return result.joined.filter((entry) => entry.queued
    && moveWork(inKillsOf(entry.to, entry), { ...entry.to }, 0).behind
      .some((part) => part !== WORK.STATUS || !isVerified(entry.to)));
}
