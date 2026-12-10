// covered_demo_work.js
// Moves the owner's work from a demo leaving the project to the copy that
// stays (#1963, covered_demos.js): each highlight's Review mark, note, Kill
// Range, tick, clip name and status, wherever the staying highlight has none
// of its own. Where both have one the staying copy's wins, except the notes,
// which are joined as Use on both joins them. What moved and what the staying
// copy's own work kept out are returned, for the messages and activity log.
//
// Two of them depend on each other, so "has none" is read with care:
// - a ticked highlight with no mark was picked by hand, so a Skip from the
//   other copy, which would untick it, stays behind;
// - a highlight already captured has the Kill Range its clip was captured
//   with, even when that is every kill, and one captured in a copy cut short
//   mid-highlight brings that copy's kills as its range.

import { HIGHLIGHT_STATUS } from './status_colors.js';
import { CURATION, isRangeModified, isSkipped, setCuration, streakUid } from './take_index.js';
import { mergedNotes } from './same_highlight_answer.js';

/** The parts of a highlight's work, named in what moveWork returns. SKIP is
 *  a Skip mark kept out by a tick, TICK a tick kept out by a Skip mark. */
export const WORK = Object.freeze({
  MARK: 'mark', SKIP: 'skip', NOTE: 'note', RANGE: 'range', CLIP_NAME: 'clipName', STATUS: 'status', TICK: 'tick',
});

const CAPTURED = new Set([HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.RENDERED]);

function hasStatus(streak) {
  return (streak.status !== undefined && streak.status !== HIGHLIGHT_STATUS.NONE) || streak.statusByHand === true;
}

const lastKill = (streak) => Math.max((streak.kills || []).length - 1, 0);

/** `from`'s Kill Range in `to`'s kill numbers, `at` being where `from`'s
 *  first kill sits in `to`. */
function rangeIn(from, at) {
  const last = lastKill(from);
  return { start: at + (from.start_index ?? 0), end: at + Math.min(from.end_index ?? last, last) };
}

// Each moves one part of `from`'s work and returns `{ moved }` or
// `{ behind }` with the part's name, or null when there was nothing to move.

function moveMark(from, to) {
  if (!from.curation || from.curation === to.curation) return null;
  if (to.curation) return { behind: WORK.MARK };
  if (from.curation === CURATION.SKIP && to.selected === true) return { behind: WORK.SKIP };
  setCuration(to, from.curation);
  return { moved: WORK.MARK };
}

function moveRange(from, to, at) {
  // A clip captured from a highlight cut short has only that copy's kills,
  // so its status, which moves below, brings them as the range.
  const capturedPart = CAPTURED.has(from.status) && !hasStatus(to) && lastKill(from) < lastKill(to);
  if (!isRangeModified(from) && !capturedPart) return null;
  const { start, end } = rangeIn(from, at);
  if ((to.start_index ?? 0) === start && (to.end_index ?? lastKill(to)) === end) return null;
  if (isRangeModified(to) || CAPTURED.has(to.status)) return { behind: WORK.RANGE };
  to.start_index = start;
  to.end_index = end;
  return { moved: WORK.RANGE };
}

function moveClipName(from, to) {
  const name = from.clipName?.trim();
  const own = to.clipName?.trim();
  if (!name || name === own) return null;
  if (own) return { behind: WORK.CLIP_NAME };
  to.clipName = from.clipName;
  return { moved: WORK.CLIP_NAME };
}

function moveStatus(from, to) {
  if (!hasStatus(from)) return null;
  if (hasStatus(to)) return to.status === from.status ? null : { behind: WORK.STATUS };
  to.status = from.status;
  if (from.statusByHand) to.statusByHand = true;
  return { moved: WORK.STATUS };
}

function moveTick(from, to) {
  if (from.selected !== true || to.selected === true) return null;
  if (isSkipped(to)) return { behind: WORK.TICK };
  to.selected = true;
  return { moved: WORK.TICK };
}

function moveNote(from, to) {
  if (!from.notes?.trim()) return null;
  const joined = mergedNotes(to.notes, from.notes);
  if (joined === (to.notes || '').trim()) return null;
  to.notes = joined;
  return { moved: WORK.NOTE };
}

/**
 * Moves `from`'s work onto `to`, in place (the file's header has the rules).
 * `at` is where `from`'s first kill sits among `to`'s kills. Returns
 * `{ moved, behind }`: the parts (WORK) that moved, and those that stayed
 * behind because `to` has its own. The caller redraws `to`, whose Kill Range
 * may have changed.
 */
export function moveWork(from, to, at) {
  // The range before the status: a status moved here came with its range.
  const parts = [
    moveMark(from, to), moveRange(from, to, at), moveClipName(from, to),
    moveStatus(from, to), moveTick(from, to), moveNote(from, to),
  ].filter(Boolean);
  return {
    moved: parts.filter((p) => p.moved).map((p) => p.moved),
    behind: parts.filter((p) => p.behind).map((p) => p.behind),
  };
}

/**
 * moveWork onto a highlight whose mark, note and Kill Range only came from
 * the saved Review marks as its demo was added: the project's own work wins
 * over those, which can be older, and they fill in only what it leaves
 * empty. Also returns `gaveWay`: null, or `{ parts, saved }`, the saved parts
 * that were dropped and the highlight as it was saved.
 */
export function moveWorkOverSaved(from, to, at) {
  const { kills, curation, notes, start_index, end_index } = to;
  const saved = { kills, curation, notes, start_index, end_index };
  setCuration(to, '');
  delete to.notes;
  to.start_index = 0;
  to.end_index = lastKill(to);
  const result = moveWork(from, to, at);
  const ownNote = to.notes?.trim();
  const parts = moveWork({ ...saved, notes: ownNote ? '' : notes }, to, 0).behind;
  if (ownNote && notes?.trim() && notes.trim() !== ownNote) parts.push(WORK.NOTE);
  return { ...result, gaveWay: parts.length > 0 ? { parts, saved } : null };
}

/**
 * Old uid -> new uid for every highlight of a leaving demo, worked on or not:
 * a take captured from it stays in the project, on the copy's highlight.
 * `moves` are findCoveredDemos'.
 */
export function movedUids(demo, moves) {
  return new Map(moves.map(({ from, to, keeper }) => [streakUid(demo.path, from), streakUid(keeper.path, to)]));
}
