// same_highlight_rows.js
// What Highlight Details does with a row another copy of its recording
// holds (#1584), kept out of detail_pane.js: which rows Select All leaves
// for a tick by hand, and the "Use on both" click, with its Undo.

import { applyAnswerToOtherCopy, restoreAnswers, snapshotAnswers, unchangedSince } from './same_highlight_answer.js';
import { CURATION } from './take_index.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { fileNameOf, folderOf } from './path_display.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { STRINGS } from './strings.js';

/** How long the button's toast (and its Undo) stays up. */
const UNDO_TOAST_MS = 8000;

/** How long Undo's refusal stays up: two sentences naming two demos, too
 *  long to read in the default 3 s. */
export const UNDO_REFUSED_TOAST_MS = 12000;

/**
 * True when Select All leaves `streak` for a tick by hand, as Review leaves
 * it out: a repeat another copy is used for, or a row with no mark of its
 * own whose other copy says Skip (queue_same_highlights.js's markOf). Its
 * checkbox stays free; a tick by hand still captures it.
 */
export function leftForHandTick(same, streak) {
  if (same.repeatOf(streak)) return true;
  return !streak.curation && same.markOf(streak) === CURATION.SKIP;
}

/** The checkbox tooltip saying why Select All leaves `streak` out, or ''
 *  when it doesn't (#1590). */
export function handTickTitle(same, streak) {
  if (same.repeatOf(streak)) return STRINGS.SAME_HIGHLIGHT.CHECKBOX_TITLE;
  return leftForHandTick(same, streak) ? STRINGS.SAME_HIGHLIGHT.OTHER_COPY_SKIP_CHECKBOX_TITLE : '';
}

/** The same-highlight note last written in each row's slot. Compared with
 *  instead of the slot's `innerHTML`, which the browser writes back differently
 *  (a non-breaking space in a tooltip becomes `&nbsp;`): a slot that always
 *  looked changed was rebuilt on every refresh, and a click on its button,
 *  whose mouse-down blurs the note and so refreshes, never landed (#1590). */
const slotNotes = new WeakMap();

/** Remembers the note the row was drawn with (the slot's first content). */
export function rememberSameNote(card, html) {
  const slot = card.querySelector('.same-highlight-slot');
  if (slot) slotNotes.set(slot, html);
}

/** A row's dim: a Skip row 0.5 (#44), a repeat that isn't Skip 0.6, else none.
 *  One rule for the draw and the redraw while a note is typed. */
export function rowDim(skipped, repeat) {
  if (skipped) return '0.5';
  return repeat ? '0.6' : '';
}

/** Dims a card's own parts by `rowDim`'s answer, and leaves its open capture
 *  history at full strength (styles.css, `.highlight-card`). */
export function dimCard(card, dim) {
  card.style.setProperty('--card-dim', dim || '1');
}

/**
 * Redraws everything a row draws from the same-highlight lookups, after a
 * typed note changed which copy is kept or flagged: the note in its slot,
 * the dim of a repeat, and the checkbox's tooltip. Only these pieces, not
 * the card, so the note being typed keeps its focus, caret and size. Returns
 * true when the note changed (its "Use on both" button is a new one for the
 * caller to wire; the header's Select All box is the caller's too).
 */
export function redrawSameRow(card, { streak, same, isShown, skipped }) {
  const slot = card.querySelector('.same-highlight-slot');
  if (!slot) return false;
  dimCard(card, rowDim(skipped, same.repeatOf(streak)));
  const box = card.querySelector('.streak-select-cb');
  if (box && !box.disabled) {
    const title = handTickTitle(same, streak);
    if (title) box.title = title;
    else box.title = STRINGS.HIGHLIGHTS.ROW_CHECK_TITLE;
  }
  const html = sameHighlightNote(streak, same, isShown);
  if (slotNotes.get(slot) === html) return false;
  slot.innerHTML = html;
  slotNotes.set(slot, html);
  return true;
}

/** The two copies' names for a message: file names, with their folders added
 *  when the names are the same (copies of one recording in two folders usually
 *  are), so "for a.dem and a.dem" never has to be guessed (#1590). */
export function demoLabels(path, otherPath) {
  const [a, b] = [fileNameOf(path), fileNameOf(otherPath)];
  if (a !== b) return [a, b];
  return [`${a} (${folderOf(path)})`, `${b} (${folderOf(otherPath)})`];
}

/**
 * Wires a row's "Use on both" button, when it has one.
 * `conflictNow()` is the other copy, asked at the press: a rescan of its demo
 * replaces it, and the row's words can stay the same. `onChanged()` redraws
 * and marks the project unsaved, after the click and after an Undo.
 * `stillInQueue(streak)`: false once a rescan or project load replaced the
 * highlight, when Undo would change rows nobody sees (#1590).
 */
export function wireUseOnBoth(card, { streak, demo, conflictNow, onChanged, stillInQueue = () => true }) {
  const button = card.querySelector('.same-highlight-use-btn');
  if (!button) return;
  button.addEventListener('click', () => {
    const conflict = conflictNow();
    if (!conflict) return;
    const before = applyAnswerToOtherCopy(streak, conflict.other);
    const after = snapshotAnswers([streak, conflict.other]);
    const [here, there] = demoLabels(demo.path, conflict.otherDemo.path);
    logFrontendEvent(STRINGS.SAME_HIGHLIGHT.usedOnBothLog(here, there));
    onChanged();
    showToast(STRINGS.SAME_HIGHLIGHT.usedOnBothToast(there), 'info', UNDO_TOAST_MS, {
      action: {
        label: STRINGS.HIGHLIGHTS.UNDO,
        onClick: () => undoUseOnBoth({ before, after, here, there, onChanged, stillInQueue }),
      },
    });
  });
}

/** The toast's Undo: puts both rows back, unless they left the queue or were
 *  changed since the click, which it says instead of overwriting (#1590). */
export function undoUseOnBoth({ before, after, here, there, onChanged, stillInQueue }) {
  const S = STRINGS.SAME_HIGHLIGHT;
  if (!after.every(({ streak }) => stillInQueue(streak))) {
    showToast(S.undoGone(here, there), 'info', UNDO_REFUSED_TOAST_MS);
    return false;
  }
  if (!unchangedSince(after)) {
    showToast(S.undoChanged(here, there), 'info', UNDO_REFUSED_TOAST_MS);
    return false;
  }
  restoreAnswers(before);
  logFrontendEvent(S.usedOnBothUndoneLog(here, there));
  onChanged();
  return true;
}
