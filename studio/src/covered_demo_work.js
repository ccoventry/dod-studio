// covered_demo_work.js
// Moves the owner's work from a demo leaving the project to the copy that
// stays (#1963, covered_demos.js): each highlight's Review mark, note, Kill
// Range, tick, clip name and status, wherever the staying highlight has none
// of its own. Where both have one the staying copy's wins, with two
// exceptions: the notes are joined as Use on both joins them, and a status a
// capture or render set overrules one set by hand or behind it, as everywhere
// else (take_index.js, #105), since its takes move too. What moved, what the
// staying copy's own work kept out and what status gave way are returned, for
// the messages and activity log.
//
// Two of them depend on each other, so "has none" is read with care:
// - a ticked highlight with no mark was picked by hand, so a Skip from the
//   other copy, which would untick it, stays behind;
// - a highlight already captured has the Kill Range its clip was captured
//   with, even when that is every kill. So a Captured or Rendered that moves
//   brings its clip's kills as the range, all that a copy cut short has
//   included, unless the staying highlight's range was narrowed: that one
//   stays, and the status stands, as when a captured highlight's range is
//   changed in Highlight Details.
//
// Two leaving copies can have different marks for a staying highlight that has
// none. Neither is then the answer: it stays without a mark, and without their
// ticks, so Review asks about it (differingMarks, the owner's call on #1590).

import { carryCapturedRange } from './captured_range.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { CURATION, isRangeModified, isSkipped, setCuration, setVerifiedStatus, streakUid } from './take_index.js';
import { mergedNotes } from './same_highlight_answer.js';

/** The parts of a highlight's work, named in what moveWork returns. SKIP is
 *  a Skip mark kept out by a tick, TICK a tick kept out by a Skip mark. */
export const WORK = Object.freeze({
  MARK: 'mark', SKIP: 'skip', NOTE: 'note', RANGE: 'range', CLIP_NAME: 'clipName', STATUS: 'status', TICK: 'tick',
});

/** The statuses that say there is a clip, in the order they are reached. */
const CLIP_STATUSES = [HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.RENDERED];
const hasClip = (streak) => CLIP_STATUSES.includes(streak.status);
/** Set by a capture or render that found the clip on disk, not by hand. */
export const isVerified = (streak) => hasClip(streak) && streak.statusByHand !== true;

function hasStatus(streak) {
  return (streak.status !== undefined && streak.status !== HIGHLIGHT_STATUS.NONE) || streak.statusByHand === true;
}

/** Whether `from`'s status goes onto `to`. */
function statusMoves(from, to) {
  if (!hasStatus(from)) return false;
  if (!hasStatus(to)) return true;
  if (!isVerified(from)) return false;
  return !isVerified(to) || CLIP_STATUSES.indexOf(from.status) > CLIP_STATUSES.indexOf(to.status);
}

const lastKill = (streak) => Math.max((streak.kills || []).length - 1, 0);

/** `from`'s Kill Range in `to`'s kill numbers, `at` being where `from`'s
 *  first kill sits in `to`. */
function rangeIn(from, at) {
  const last = lastKill(from);
  return { start: at + (from.start_index ?? 0), end: at + Math.min(from.end_index ?? last, last) };
}

/** Whether `streak`'s Kill Range is `start` to `end`. */
function hasRange(streak, { start, end }) {
  return (streak.start_index ?? 0) === start && (streak.end_index ?? lastKill(streak)) === end;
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
  const withClip = hasClip(from) && statusMoves(from, to);
  if (!isRangeModified(from) && !withClip) return null;
  const { start, end } = rangeIn(from, at);
  if (hasRange(to, { start, end })) return null;
  if (isRangeModified(to) || (hasClip(to) && !withClip)) return { behind: WORK.RANGE };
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

function moveStatus(from, to, at) {
  if (!statusMoves(from, to)) return hasStatus(from) && to.status !== from.status ? { behind: WORK.STATUS } : null;
  setVerifiedStatus(to, from.status);
  if (from.statusByHand) to.statusByHand = true;
  carryCapturedRange(from, to, at);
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
 * `{ moved, behind, overruled, clip, clipDiffers }`: the parts (WORK) that moved, those that
 * stayed behind because `to` has its own, `to`'s own status when `from`'s
 * replaced it (`{ status, byHand }`, else null), and, when `from` is Captured
 * or Rendered, the kills its clip has in `to`'s numbers (`{ start, end }`,
 * else null) and whether `to`'s Kill Range is now another (`clipDiffers`): the
 * take moves whatever the status did. The caller redraws `to`, whose Kill
 * Range may have changed. `unanswered`: the leaving copies' marks differ
 * (differingMarks), so no mark moves, nor the tick of a marked one.
 */
export function moveWork(from, to, at, { unanswered = false } = {}) {
  const overruled = hasStatus(to) && statusMoves(from, to)
    ? { status: to.status ?? HIGHLIGHT_STATUS.NONE, byHand: to.statusByHand === true } : null;
  const clip = hasClip(from) ? rangeIn(from, at) : null;
  // The range before the status: a status moved here came with its range.
  const parts = [
    !unanswered && moveMark(from, to), moveRange(from, to, at), moveClipName(from, to),
    moveStatus(from, to, at), !(unanswered && from.curation) && moveTick(from, to), moveNote(from, to),
  ].filter(Boolean);
  return {
    moved: parts.filter((p) => p.moved).map((p) => p.moved),
    behind: parts.filter((p) => p.behind).map((p) => p.behind),
    overruled,
    clip,
    clipDiffers: clip !== null && !hasRange(to, clip),
  };
}

/** The parts of a highlight's work that can come from the saved Review marks. */
export const SAVED_WORK = new Set([WORK.MARK, WORK.NOTE, WORK.RANGE]);

/** Takes the `parts` (of SAVED_WORK) of `to`'s work off it, and returns them as
 *  a highlight with that work alone. */
function takeSavedOff(to, parts) {
  const saved = { kills: to.kills };
  if (parts.has(WORK.MARK)) {
    saved.curation = to.curation;
    setCuration(to, '');
  }
  if (parts.has(WORK.NOTE)) {
    saved.notes = to.notes;
    delete to.notes;
  }
  if (parts.has(WORK.RANGE)) {
    Object.assign(saved, { start_index: to.start_index, end_index: to.end_index });
    Object.assign(to, { start_index: 0, end_index: lastKill(to) });
  }
  return saved;
}

/**
 * moveWork onto a highlight whose mark, note and Kill Range only came from
 * the saved Review marks as its demo was added: the project's own work wins
 * over those, which can be older, and they fill in only what it leaves
 * empty. Also returns `gaveWay`: null, or `{ parts, saved }`, the saved parts
 * that were dropped and the highlight as it was saved, and `stillSaved`, the
 * saved parts that filled in: the work of a second copy wins over those too,
 * with `savedParts` set to them. An `unanswered`
 * highlight (moveWork's) loses its saved mark too: the project's are newer.
 */
export function moveWorkOverSaved(from, to, at, { unanswered = false, savedParts = SAVED_WORK } = {}) {
  const saved = takeSavedOff(to, savedParts);
  const { curation, notes } = saved;
  const result = moveWork(from, to, at, { unanswered });
  const ownNote = to.notes?.trim();
  const { moved: filledIn, behind: parts } = moveWork({ ...saved, notes: ownNote ? '' : notes }, to, 0, { unanswered });
  if (unanswered && curation) parts.unshift(WORK.MARK);
  if (ownNote && notes?.trim() && notes.trim() !== ownNote) parts.push(WORK.NOTE);
  return { ...result, gaveWay: parts.length > 0 ? { parts, saved } : null, stillSaved: new Set(filledIn) };
}

/** The fields that hold a highlight's work. */
const WORK_FIELDS = ['curation', 'notes', 'start_index', 'end_index', 'clipName', 'status', 'statusByHand', 'capturedRange', 'selected'];

/**
 * moveWork with `from`'s work winning over `to`'s own, which only fills in
 * what `from` lacks: the same rules, the other way round (the notes are
 * joined, and a status a capture or render set on `to` still stands over one
 * set by hand). `behind` are then the parts of `to`'s own that gave way,
 * `overruled` is `from`'s status when `to`'s stood, `clip` and `clipDiffers`
 * are of `to`'s own clip, and `own` is `to` as it was.
 */
export function moveWorkWinning(from, to, at) {
  const own = { ...to };
  const { start, end } = rangeIn(from, at);
  const both = { ...from, kills: to.kills, start_index: start, end_index: end };
  carryCapturedRange(from, both, at);
  const { behind, overruled, clip, clipDiffers } = moveWork(own, both, 0);
  WORK_FIELDS.forEach((field) => {
    if (both[field] === undefined) delete to[field];
    else to[field] = both[field];
  });
  return { behind, overruled, clip, clipDiffers, own };
}

/**
 * The staying highlights left without an answer because the copies leaving
 * for them were marked differently: each -> `[{ demo, mark }]`, in `plans`'
 * order. `plans` are findCoveredDemos'. `hasOwnMark(move, demo)` whether the
 * staying highlight has a mark that wins over theirs, `counts(move, demo)`
 * whether a leaving highlight's mark is the project's own.
 */
export function differingMarks(plans, { hasOwnMark, counts }) {
  const marks = new Map();
  plans.forEach(({ demo, moves }) => moves.forEach((move) => {
    if (!move.from.curation || hasOwnMark(move, demo) || !counts(move, demo)) return;
    if (!marks.has(move.to)) marks.set(move.to, []);
    marks.get(move.to).push({ demo, mark: move.from.curation });
  }));
  return new Map([...marks].filter(([, given]) => new Set(given.map((g) => g.mark)).size > 1));
}

/**
 * Old uid -> new uid for every highlight of a leaving demo, worked on or not:
 * a take captured from it stays in the project, on the copy's highlight.
 * `moves` are findCoveredDemos'.
 */
export function movedUids(demo, moves) {
  return new Map(moves.map(({ from, to, keeper }) => [streakUid(demo.path, from), streakUid(keeper.path, to)]));
}
