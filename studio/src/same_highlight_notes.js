// same_highlight_notes.js
// The line Highlight Details puts under a highlight's kill count when
// another copy of its recording is in the queue (#1584): "Same as highlight N
// in <demo>" on a repeat, "Answered differently on the other copy (<demo>)"
// on both copies of a highlight answered differently, and "Answered Keep on
// <demo>" on a kept highlight whose repeat was answered and it wasn't. Text
// only: nothing here changes a highlight.

import { escapeHtml } from './html.js';
import { fileNameOf, folderOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** No notes, for a pane wired without queue_same_highlights.js. */
export const NO_SAME_HIGHLIGHTS = Object.freeze({
  repeatOf: () => null, conflictOf: () => null, answeredElsewhereOf: () => null,
});

const line = (text, title) => `<div class="same-highlight-badge" title="${escapeHtml(title)}">${escapeHtml(text)}</div>`;

/**
 * The note for `streak`, as HTML, or '' when it has none. `same` is
 * queue_same_highlights.js's lookups; `rowNumber(demo, streak)` is the row
 * Highlight Details gives a highlight under the current Player filter
 * (null when the filter hides it, then its place in the demo is used).
 */
export function sameHighlightNote(streak, same, rowNumber) {
  const S = STRINGS.SAME_HIGHLIGHT;
  const repeat = same.repeatOf(streak);
  if (repeat) {
    const number = rowNumber(repeat.keptDemo, repeat.kept) ?? repeat.number;
    const name = fileNameOf(repeat.keptDemo.path);
    return line(S.badge(number, name), S.badgeTitle(number, name, folderOf(repeat.keptDemo.path), repeat.piece));
  }
  const conflict = same.conflictOf(streak);
  if (conflict) {
    const name = fileNameOf(conflict.otherDemo.path);
    return line(S.conflictBadge(name), S.conflictTitle(name, folderOf(conflict.otherDemo.path), conflict.other.curation, (conflict.other.notes || '').trim()));
  }
  const elsewhere = same.answeredElsewhereOf(streak);
  if (elsewhere) {
    const name = fileNameOf(elsewhere.demo.path);
    return line(S.answeredOn(elsewhere.curation, name), S.answeredOnTitle(name, folderOf(elsewhere.demo.path), elsewhere.notes));
  }
  return '';
}
