// same_highlight_notes.js
// The line Highlight Details puts under a highlight's kill count when
// another copy of its recording is in the queue (#1584): "Same as highlight N
// in <demo>" on a repeat, "Answered differently on the other copy (<demo>)"
// on both copies of a highlight answered differently, and "Answered Keep on
// <demo>" on a kept highlight whose repeat was answered and it wasn't. Text
// only, plus the "Use on both" button on a highlight answered
// differently, which detail_pane.js wires to applyAnswerToOtherCopy.

import { escapeHtml } from './html.js';
import { fileNameOf, folderOf } from './path_display.js';
import { STRINGS } from './strings.js';

const line = (text, title) => `<div class="same-highlight-badge" title="${escapeHtml(title)}">${escapeHtml(text)}</div>`;

/** The row Highlight Details gives `streak` in `demo` among the rows
 *  `isShown(demo, streak)` lets through (the Player filter), or null when
 *  it is filtered out. */
export function shownRowNumber(demo, streak, isShown) {
  const n = (demo.streaks || []).filter((s) => isShown(demo, s)).indexOf(streak);
  return n < 0 ? null : n + 1;
}

/**
 * The note for `streak`, as HTML, or '' when it has none. `same` is
 * queue_same_highlights.js's lookups; `isShown(demo, streak)` is Highlight
 * Details' Player filter, so "highlight N" is the row number shown (its
 * place in the demo when the filter hides it).
 */
export function sameHighlightNote(streak, same, isShown) {
  const S = STRINGS.SAME_HIGHLIGHT;
  const repeat = same.repeatOf(streak);
  if (repeat) {
    const number = shownRowNumber(repeat.keptDemo, repeat.kept, isShown) ?? repeat.number;
    const name = fileNameOf(repeat.keptDemo.path);
    return line(S.badge(number, name), S.badgeTitle(number, name, folderOf(repeat.keptDemo.path), repeat.piece));
  }
  const conflict = same.conflictOf(streak);
  if (conflict) {
    const name = fileNameOf(conflict.otherDemo.path);
    // One short line in the narrow Kills column: the flag, its button, the
    // other copy's name and answer in the tooltip.
    const title = S.conflictTitle(name, folderOf(conflict.otherDemo.path), conflict.other.curation, (conflict.other.notes || '').trim());
    return `<div class="same-highlight-conflict-line"><span class="same-highlight-badge same-highlight-conflict" title="${escapeHtml(title)}">${escapeHtml(S.CONFLICT_BADGE)}</span>`
      + `<button type="button" class="same-highlight-use-btn" title="${escapeHtml(S.USE_ON_BOTH_TITLE)}">${escapeHtml(S.USE_ON_BOTH)}</button></div>`;
  }
  const elsewhere = same.answeredElsewhereOf(streak);
  if (elsewhere) {
    const name = fileNameOf(elsewhere.demo.path);
    return line(S.answeredOn(elsewhere.curation, name), S.answeredOnTitle(name, folderOf(elsewhere.demo.path), elsewhere.notes));
  }
  return '';
}
