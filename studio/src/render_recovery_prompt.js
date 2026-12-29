// render_recovery_prompt.js
// The Render Batch Interrupted dialog: at start-up, when the last render batch
// didn't finish (#770), Studio offers it back. It has to be answered before
// the rest of Studio can be used, as other programs make you choose first
// (the owner's call on #2362): Recover and Discard are the only answers.
// Escape, a click beside the box and the window's X answer nothing; closing
// Studio leaves the recovery file as it is, so the next start asks again.
// render_pane.js acts on the answer.

import { takeDialogFocus, returnDialogFocus } from './dialog_focus.js';
import { STRINGS } from './strings.js';

/** What the user picked. */
export const RECOVERY_ANSWER = Object.freeze({ RECOVER: 'recover', DISCARD: 'discard' });

/** On `<body>` while the dialog is up: styles.css keeps the toasts' buttons,
 *  drawn over every dialog's scrim, from being pressed meanwhile. */
const OPEN_CLASS = 'render-recovery-open';

/**
 * Shows the dialog for `summary` (check_render_autosave's: `source_folder`,
 * `completed_count`, `pending_count`) and resolves with the RECOVERY_ANSWER of
 * the button the user pressed, once the dialog has closed. The scrim keeps the
 * mouse off the page; the keyboard is the dialog's too while it is open: the
 * focus starts on its box, where Enter and Space press nothing, Tab goes round
 * its two buttons (dialog_focus.js), a press beside the box leaves it where it
 * is, and it goes back where it was on close.
 * Resolves null, showing nothing, on a page without the dialog.
 */
export function askRenderRecovery(summary) {
  const modal = document.querySelector('#render-recovery-modal');
  const recoverBtn = document.querySelector('#render-recovery-recover-btn');
  const discardBtn = document.querySelector('#render-recovery-discard-btn');
  if (!modal || !recoverBtn || !discardBtn) return Promise.resolve(null);
  fillCounts(summary);
  modal.style.display = 'flex';
  document.body?.classList.add(OPEN_CLASS);
  const answer = new Promise((resolve) => {
    const close = (choice) => {
      recoverBtn.removeEventListener('click', onRecover);
      discardBtn.removeEventListener('click', onDiscard);
      modal.removeEventListener('mousedown', keepFocusOnScrimPress);
      modal.style.display = 'none';
      document.body?.classList.remove(OPEN_CLASS);
      returnDialogFocus(modal);
      resolve(choice);
    };
    const onRecover = () => close(RECOVERY_ANSWER.RECOVER);
    const onDiscard = () => close(RECOVERY_ANSWER.DISCARD);
    recoverBtn.addEventListener('click', onRecover);
    discardBtn.addEventListener('click', onDiscard);
    modal.addEventListener('mousedown', keepFocusOnScrimPress);
  });
  takeDialogFocus(modal);
  return answer;
}

/** The browser moves the focus to the page on a press on the scrim, which can't
 *  hold it, and Enter then no longer presses the button that had it (#2356). A
 *  press inside the box keeps its default. */
function keepFocusOnScrimPress(e) {
  if (e.target === e.currentTarget) e.preventDefault();
}

function fillCounts(summary) {
  const set = (sel, text) => {
    const el = document.querySelector(sel);
    if (el) el.textContent = text;
  };
  set('#render-recovery-source', summary.source_folder || STRINGS.RENDER.UNKNOWN_SOURCE_FOLDER);
  set('#render-recovery-completed', String(summary.completed_count));
  set('#render-recovery-pending', String(summary.pending_count));
}
