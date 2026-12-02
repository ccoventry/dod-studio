// same_highlight_rows.js
// What Highlight Details does with a row another copy of its recording
// holds (#1584), kept out of detail_pane.js: which rows Select All leaves
// for a tick by hand, and the "Use on both" click, with its Undo.

import { applyAnswerToOtherCopy, restoreAnswers } from './same_highlight_answer.js';
import { CURATION } from './take_index.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** How long the button's toast (and its Undo) stays up. */
const UNDO_TOAST_MS = 8000;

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

/**
 * Wires a row's "Use on both" button, when it has one.
 * `conflict` is the other copy as the row was drawn; `onChanged()` redraws
 * and marks the project unsaved, after the click and after an Undo.
 */
export function wireUseOnBoth(tr, { streak, demo, conflict, onChanged }) {
  const button = tr.querySelector('.same-highlight-use-btn');
  if (!button || !conflict) return;
  button.addEventListener('click', () => {
    const before = applyAnswerToOtherCopy(streak, conflict.other);
    const here = fileNameOf(demo.path);
    const there = fileNameOf(conflict.otherDemo.path);
    logFrontendEvent(STRINGS.SAME_HIGHLIGHT.usedOnBothLog(here, there));
    onChanged();
    showToast(STRINGS.SAME_HIGHLIGHT.usedOnBothToast(there), 'info', UNDO_TOAST_MS, {
      action: {
        label: STRINGS.HIGHLIGHTS.UNDO,
        onClick: () => {
          restoreAnswers(before);
          logFrontendEvent(STRINGS.SAME_HIGHLIGHT.usedOnBothUndoneLog(here, there));
          onChanged();
        },
      },
    });
  });
}
