// same_highlight_notes.js
// The lines Highlight Details puts on a highlight's card when
// another copy of its recording is in the queue (#1584), the other demo's
// name at the end: "Same as highlight N in" on a repeat; what the
// other copy has ("Marked Keep in the other copy", "Different note in the
// other copy") on both copies of a highlight whose marks or notes differ
// (#1963); "Marked Keep in" on a kept highlight with no mark or note
// whose repeat has one; and "Answered differently on two other copies" on one
// whose repeats were marked differently (#1590), the copies in the tooltip.
// Text only, plus the "Use on both" button where the two differ, which
// detail_pane.js wires to applyAnswerToOtherCopy.

import { escapeHtml } from './html.js';
import { fileNameOf, folderOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** The end of a demo's name that always shows: copies of one recording
 *  usually start alike and differ there (`_split1_tensions`). Short, so the
 *  start still has room on the narrowest card. */
const NAME_END_CHARS = 6;

/** A demo's name on one line, cut in its middle when the card is too
 *  narrow for it (styles.css). Without `.dem`, to leave more of the name;
 *  the tooltip has all of it. */
function nameLine(fileName) {
  const name = fileName.replace(/\.dem$/i, '');
  const at = Math.max(name.length - NAME_END_CHARS, 0);
  return `<span class="same-highlight-name"><span class="same-highlight-name-start">${escapeHtml(name.slice(0, at))}</span><span>${escapeHtml(name.slice(at))}</span></span>`;
}

const line = (text, name, title) => `<div class="same-highlight-badge" title="${escapeHtml(title)}">${escapeHtml(text)} ${nameLine(name)}</div>`;

/** The row Highlight Details gives `streak` in `demo` among the rows
 *  `isShown(demo, streak)` lets through (the Player filter), or null when
 *  it is filtered out. */
function shownRowNumber(demo, streak, isShown) {
  const n = (demo.streaks || []).filter((s) => isShown(demo, s)).indexOf(streak);
  return n < 0 ? null : n + 1;
}

/** What the other copy has that `streak` doesn't: its mark when the marks
 *  differ, else its note, "different" only when this row has one too. */
function differenceText(streak, other) {
  const S = STRINGS.SAME_HIGHLIGHT;
  if ((streak.curation || null) !== (other.curation || null)) {
    return other.curation ? S.otherCopyMarked(other.curation) : S.OTHER_COPY_NOT_MARKED;
  }
  if (!(other.notes || '').trim()) return S.OTHER_COPY_NO_NOTE;
  return (streak.notes || '').trim() ? S.OTHER_COPY_OTHER_NOTE : S.OTHER_COPY_HAS_NOTE;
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
    return line(S.badge(number), name, S.badgeTitle(number, name, folderOf(repeat.keptDemo.path), repeat.piece));
  }
  const conflict = same.conflictOf(streak);
  if (conflict) {
    const name = fileNameOf(conflict.otherDemo.path);
    const title = S.conflictTitle(name, folderOf(conflict.otherDemo.path), conflict.other.curation, (conflict.other.notes || '').trim());
    return `<div class="same-highlight-conflict-line"><div class="same-highlight-badge same-highlight-conflict" title="${escapeHtml(title)}">${escapeHtml(differenceText(streak, conflict.other))} ${nameLine(name)}</div>`
      + `<button type="button" class="same-highlight-use-btn" title="${escapeHtml(S.USE_ON_BOTH_TITLE)}">${escapeHtml(S.USE_ON_BOTH)}</button></div>`;
  }
  const elsewhere = same.answeredElsewhereOf(streak);
  if (elsewhere?.differ) {
    const copies = elsewhere.differ.map(({ demo, curation, notes }) => ({ demoName: fileNameOf(demo.path), folder: folderOf(demo.path), mark: curation, notes }));
    return `<div class="same-highlight-badge same-highlight-conflict" title="${escapeHtml(S.copiesDifferTitle(copies))}">${escapeHtml(S.copiesDiffer(copies.length))}</div>`;
  }
  if (elsewhere) {
    const name = fileNameOf(elsewhere.demo.path);
    return line(S.answeredOn(elsewhere.curation), name, S.answeredOnTitle(name, folderOf(elsewhere.demo.path), elsewhere.notes));
  }
  return '';
}
