// same_highlight_answer.js
// The owner's "Use on both" (#1584): on a highlight answered
// differently on two copies of one recording, puts this row's Review mark on
// the other copy and makes the two notes one, so the copies agree and only
// the kept one is reviewed. The one place this feature writes a highlight,
// and only from that click; an Undo puts both back as they were.

import { setCuration } from './take_index.js';

/** Two notes as one: either alone, one copy of the same note, or both
 *  joined, so pressing the button never loses a note. */
export function mergedNotes(a, b) {
  const x = (a || '').trim();
  const y = (b || '').trim();
  if (!x || x === y) return y || x;
  if (!y) return x;
  return `${x} / ${y}`;
}

/** What a highlight held before the button, for Undo. */
function snapshotOf(streak) {
  return { streak, curation: streak.curation, notes: streak.notes, selected: streak.selected };
}

/** What `streaks` hold right after the button, so its Undo can tell they
 *  were changed since (unchangedSince). */
export function snapshotAnswers(streaks) {
  return streaks.map(snapshotOf);
}

/** True while each highlight still holds what `snapshots` saw: an Undo then
 *  puts back only what the button wrote, never a later change (#1590). */
export function unchangedSince(snapshots) {
  return snapshots.every(({ streak, curation, notes, selected }) =>
    streak.curation === curation && streak.notes === notes && streak.selected === selected);
}

/**
 * Puts `from`'s Review mark on `to` (through setCuration, so a Skip unticks)
 * and the two notes, merged (mergedNotes), on both. A `from` with a note
 * and no mark leaves `to`'s mark as it is (#1590). Returns what Undo needs
 * (restoreAnswers). The caller redraws and marks the project unsaved.
 */
export function applyAnswerToOtherCopy(from, to) {
  const before = [snapshotOf(from), snapshotOf(to)];
  const notes = mergedNotes(from.notes, to.notes);
  if (from.curation) setCuration(to, from.curation);
  if (notes) {
    from.notes = notes;
    to.notes = notes;
  }
  return before;
}

/** Undo for applyAnswerToOtherCopy: puts back each highlight's mark, note
 *  and tick exactly as they were. */
export function restoreAnswers(before) {
  before.forEach(({ streak, curation, notes, selected }) => {
    if (curation === undefined) delete streak.curation;
    else streak.curation = curation;
    if (notes === undefined) delete streak.notes;
    else streak.notes = notes;
    if (selected === undefined) delete streak.selected;
    else streak.selected = selected;
  });
}
