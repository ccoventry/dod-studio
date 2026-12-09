// covered_demo_work.js
// Moves the owner's work from a demo leaving the project to the copy that
// stays (#1963, covered_demos.js): each highlight's Review mark, note, Kill
// Range, tick, clip name and status, wherever the staying highlight has none
// of its own. Where both have one the staying copy's wins, except the notes,
// which are joined as Use on both joins them. What the staying copy's own
// work kept out is returned, for the activity log.
//
// Two of them depend on each other, so "has none" is read with care:
// - a ticked highlight with no mark was picked by hand, so a Skip from the
//   other copy, which would untick it, stays behind;
// - a highlight already captured has the Kill Range its clip was captured
//   with, even when that is every kill.

import { HIGHLIGHT_STATUS } from './status_colors.js';
import { CURATION, isRangeModified, isSkipped, setCuration, streakUid } from './take_index.js';
import { mergedNotes } from './same_highlight_answer.js';

/** The parts of a highlight's work, named in what moveWork returns. */
export const WORK = Object.freeze({
  MARK: 'mark', RANGE: 'range', CLIP_NAME: 'clipName', STATUS: 'status', TICK: 'tick',
});

const CAPTURED = new Set([HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.RENDERED]);

function hasStatus(streak) {
  return (streak.status !== undefined && streak.status !== HIGHLIGHT_STATUS.NONE) || streak.statusByHand === true;
}

/** `from`'s Kill Range in `to`'s kill numbers, `at` being where `from`'s
 *  first kill sits in `to`. */
function rangeIn(from, at) {
  const last = Math.max((from.kills || []).length - 1, 0);
  return { start: at + (from.start_index ?? 0), end: at + Math.min(from.end_index ?? last, last) };
}

// Each returns whether `from`'s value was kept out by a different one on `to`.

function moveMark(from, to) {
  if (!from.curation || from.curation === to.curation) return false;
  if (to.curation || (from.curation === CURATION.SKIP && to.selected === true)) return true;
  setCuration(to, from.curation);
  return false;
}

function moveRange(from, to, at) {
  if (!isRangeModified(from)) return false;
  const { start, end } = rangeIn(from, at);
  if (isRangeModified(to) || CAPTURED.has(to.status)) {
    const last = Math.max((to.kills || []).length - 1, 0);
    return (to.start_index ?? 0) !== start || (to.end_index ?? last) !== end;
  }
  to.start_index = start;
  to.end_index = end;
  return false;
}

function moveClipName(from, to) {
  const name = from.clipName?.trim();
  const own = to.clipName?.trim();
  if (!name || name === own) return false;
  if (own) return true;
  to.clipName = from.clipName;
  return false;
}

function moveStatus(from, to) {
  if (!hasStatus(from)) return false;
  if (hasStatus(to)) return to.status !== from.status;
  to.status = from.status;
  if (from.statusByHand) to.statusByHand = true;
  return false;
}

function moveTick(from, to) {
  if (from.selected !== true || to.selected === true) return false;
  if (isSkipped(to)) return true;
  to.selected = true;
  return false;
}

/**
 * Moves `from`'s work onto `to`, in place (the file's header has the rules).
 * `at` is where `from`'s first kill sits among `to`'s kills. Returns the
 * parts (WORK) that stayed behind because `to` has its own. The caller
 * redraws `to`, whose Kill Range may have changed.
 */
export function moveWork(from, to, at) {
  // The range before the status: a status moved here came with its range.
  const behind = [
    [WORK.MARK, moveMark(from, to)],
    [WORK.RANGE, moveRange(from, to, at)],
    [WORK.CLIP_NAME, moveClipName(from, to)],
    [WORK.STATUS, moveStatus(from, to)],
    [WORK.TICK, moveTick(from, to)],
  ].filter(([, stayed]) => stayed).map(([part]) => part);
  if (from.notes?.trim()) to.notes = mergedNotes(to.notes, from.notes);
  return behind;
}

/**
 * Old uid -> new uid for every highlight of a leaving demo, worked on or not:
 * a take captured from it stays in the project, on the copy's highlight.
 * `moves` are findCoveredDemos'.
 */
export function movedUids(demo, moves) {
  return new Map(moves.map(({ from, to, keeper }) => [streakUid(demo.path, from), streakUid(keeper.path, to)]));
}
