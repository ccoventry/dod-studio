// Themed replacement for @tauri-apps/plugin-dialog's confirm() at plain
// delete-confirmation call sites. The native dialog is WebView2's own
// unstyleable box (plain white, default OK/Cancel) and clashes with the
// app's dark theme; main.js's #clear-all-modal already proved the pattern
// for the richer tracked-delete case (with a Save-First escalation), this
// generalizes the same "ask, await the answer" Promise shape for the plain
// case that just needs a themed Confirm/Cancel. See issue #43.
import { returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { STRINGS } from './strings.js';

let pendingResolve = null;
// What the open dialog's caller is told when another takes its place;
// undefined: nothing, as most callers have no use for it.
let pendingReplacedAnswer;
// The dialog drawn over the open question (drawOverQuestion), if one is.
let drawnOver = null;
let modal, titleEl, messageEl, okBtn, cancelBtn, detailsEl, footerEl, choicesEl;

export function initThemedConfirm() {
  modal = document.querySelector('#themed-confirm-modal');
  if (!modal) return;
  titleEl = document.querySelector('#themed-confirm-title');
  messageEl = document.querySelector('#themed-confirm-message');
  okBtn = document.querySelector('#themed-confirm-ok-btn');
  cancelBtn = document.querySelector('#themed-confirm-cancel-btn');
  // A list under the message, and a line after it, for dialogs that need
  // more than a sentence (#477's moved demos). Made here so every page that
  // hosts the modal gets them.
  if (messageEl && !detailsEl) {
    detailsEl = document.createElement('div');
    detailsEl.id = 'themed-confirm-details';
    detailsEl.style.cssText = 'display: none; flex-direction: column; gap: 10px; margin: 10px 0; max-height: 50vh; overflow-y: auto;';
    footerEl = document.createElement('p');
    footerEl.id = 'themed-confirm-footer';
    footerEl.style.display = 'none';
    // Extra answers for a question with more than yes and no (`choices`).
    choicesEl = document.createElement('div');
    choicesEl.id = 'themed-confirm-choices';
    choicesEl.style.cssText = 'display: none; flex-wrap: wrap; gap: 8px; margin-top: 12px;';
    messageEl.after(detailsEl, footerEl, choicesEl);
  }

  okBtn?.addEventListener('click', () => resolveAndClose(true));
  cancelBtn?.addEventListener('click', () => resolveAndClose(false));
}

/** Esc answers the open box as its Cancel button would, only while that
 *  button is shown: a notice with one button, or a wait the code ends, has no
 *  answer Esc could stand for ("Close anyway" is destructive). The box is
 *  drawn over every other dialog (styles.css), so the key is its own: no other
 *  listener hears it, a dialog's own capturing one on the window added after
 *  this box opened included. A dialog drawn over the question keeps the key off it. */
function cancelOnEscape(e) {
  if (drawnOver && drawnOver.style.display !== 'none') return;
  if (e.key !== 'Escape' || !pendingResolve || !cancelBtn || cancelBtn.style.display === 'none') return;
  e.preventDefault();
  e.stopImmediatePropagation();
  resolveAndClose(false);
}

/** Draws `dialog`, a `.modal` element about to open, over the question that is open, if
 *  one is. The question is otherwise over every dialog (styles.css), and closing Studio
 *  asks about unsaved changes whatever is up: underneath it that couldn't be answered.
 *  A question that opens later is on top again. */
export function drawOverQuestion(dialog) {
  drawnOver?.classList.toggle('over-question', false);
  drawnOver = pendingResolve ? dialog : null;
  drawnOver?.classList.toggle('over-question', true);
}

function resolveAndClose(result) {
  if (modal) modal.style.display = 'none';
  globalThis.window?.removeEventListener('keydown', cancelOnEscape, true);
  const resolve = pendingResolve;
  pendingResolve = null;
  returnDialogFocus(modal);
  resolve?.(result);
}

/**
 * Same Promise<boolean> shape as plugin-dialog's confirm(message, options),
 * so it drops into existing `await confirm(...)` call sites unchanged.
 *
 * `details`: an optional list shown under the message, one entry per item,
 * each `{ primary, secondary, title }` (a main line, a smaller second line,
 * or an array of them, one per line, and a hover text). `footer`: an optional line after the list.
 * `focusConfirm`: the confirm button takes focus, so Enter picks it; only for
 * a question whose yes loses nothing. Any other dialog's box takes it, where
 * Enter picks nothing (dialog_focus.js).
 * `choices`: more answers than yes and no, `[{ id, label, destructive?,
 * primary? }]`, shown as buttons under the message. The promise then resolves
 * to the clicked one's `id`, or false for the cancel button; the confirm
 * button is not shown. (Review's missing-demo question, #1376.) A
 * `destructive` choice is red; a `primary` one has the accent fill, for the
 * answer that loses nothing (#1981).
 * `destructive`: the confirm button is red, for a yes that deletes, recycles,
 * overwrites or throws work away; every other confirm uses the accent colour
 * (#880).
 * `replacedAnswer`: what the promise resolves to when another themedConfirm
 * takes this one's place. Left out, it then never settles
 * (themed_confirm_turn.js asks again instead).
 * `redraw`: the open question again with more in it (themed_confirm_merge.js),
 * so a dialog drawn over it stays there.
 */
export function themedConfirm(message, { title, confirmLabel, cancelLabel, details, footer, hideCancel = false, hideConfirm = false, focusConfirm = false, destructive = false, choices = null, replacedAnswer, redraw = false } = {}) {
  if (pendingResolve && pendingReplacedAnswer !== undefined) pendingResolve(pendingReplacedAnswer);
  if (!redraw) drawOverQuestion(null);
  pendingReplacedAnswer = replacedAnswer;
  if (titleEl) titleEl.textContent = title || STRINGS.THEMED_CONFIRM_MODAL.TITLE_DEFAULT;
  if (messageEl) messageEl.textContent = message;
  if (detailsEl) {
    detailsEl.replaceChildren(...(details || []).map((item) => {
      const entry = document.createElement('div');
      entry.className = 'themed-confirm-detail';
      if (item.title) entry.title = item.title;
      const primary = document.createElement('div');
      primary.textContent = item.primary;
      primary.style.cssText = 'font-weight: 600; word-break: break-word;';
      entry.append(primary);
      for (const line of [item.secondary || []].flat()) {
        const secondary = document.createElement('div');
        secondary.textContent = line;
        secondary.style.cssText = 'font-size: 0.85em; color: var(--text-muted); word-break: break-word;';
        entry.append(secondary);
      }
      return entry;
    }));
    detailsEl.style.display = details && details.length ? 'flex' : 'none';
  }
  if (footerEl) {
    footerEl.textContent = footer || '';
    footerEl.style.display = footer ? '' : 'none';
  }
  if (choicesEl) {
    choicesEl.replaceChildren(...(choices || []).map((choice) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = choice.label;
      button.className = choice.destructive ? 'danger-btn' : choice.primary ? 'primary-btn' : '';
      button.addEventListener('click', () => resolveAndClose(choice.id));
      return button;
    }));
    choicesEl.style.display = choices && choices.length ? 'flex' : 'none';
  }
  if (okBtn) {
    okBtn.textContent = confirmLabel || STRINGS.THEMED_CONFIRM_MODAL.CONFIRM_BUTTON;
    // `hideConfirm`: a wait the code ends (dismissThemedConfirm), not a question.
    okBtn.style.display = hideConfirm || choices ? 'none' : '';
    okBtn.classList.toggle('danger-btn', !!destructive);
    okBtn.classList.toggle('primary-btn', !destructive);
  }
  if (cancelBtn) {
    cancelBtn.textContent = cancelLabel || STRINGS.THEMED_CONFIRM_MODAL.CANCEL_BUTTON;
    // `hideCancel`: a notice with one button, not a question.
    cancelBtn.style.display = hideCancel ? 'none' : '';
  }
  if (modal) modal.style.display = 'flex';
  // Capturing, so it runs before a dialog beneath closes itself on this key.
  // Added once however many questions replace each other.
  globalThis.window?.addEventListener('keydown', cancelOnEscape, true);
  // Before the focus moves: the field it leaves runs its change handler then,
  // which must find this dialog open, and may ask a question of its own.
  const answer = new Promise((resolve) => { pendingResolve = resolve; });
  takeDialogFocus(modal, focusConfirm ? okBtn : null);
  return answer;
}

/** Rewrites the open dialog's message, for a line worked out after it
 *  opened (#937's rescan time) or a wait that counts down. Does nothing
 *  once it has closed. */
export function setThemedConfirmMessage(message) {
  if (pendingResolve && messageEl) messageEl.textContent = message;
}

/** Closes the open dialog from code, answering it with `result`: for a
 *  wait that ends on its own. Does nothing when no dialog is open. */
export function dismissThemedConfirm(result) {
  if (pendingResolve) resolveAndClose(result);
}

/** Whether the open dialog's caller would never hear back if another took its
 *  place now: it gave no `replacedAnswer`. A question that can't wait (Studio
 *  is closing) answers such a one no first; the others see to it themselves. */
export function wouldStayUnanswered() {
  return pendingResolve !== null && pendingReplacedAnswer === undefined;
}

/** Whether a dialog is open now. A second `themedConfirm` replaces the open
 *  one, whose caller never hears back unless it gave a `replacedAnswer`, so a
 *  prompt nobody clicked for (batch_resume.js, themed_confirm_turn.js,
 *  themed_confirm_merge.js) waits for this to clear. */
export function isThemedConfirmOpen() {
  return pendingResolve !== null;
}

/** Whether any dialog is on screen: this one, or one of the app's own
 *  `.modal` windows (Render Batch Interrupted shows its own, not through
 *  themedConfirm). Prompts that open by themselves at start-up wait for this
 *  to clear, so they come one at a time instead of on top of each other.
 *  `doc` and `view` are for tests. */
export function isAnyDialogOpen(doc = globalThis.document, view = globalThis) {
  return isDialogOpenBesides(null, doc, view);
}

/** Whether a dialog drawn over `own`, a `.modal` element, is on screen: this
 *  one, or a `.modal` with a higher z-index (styles.css), whose key Esc is. */
export function isDialogAbove(own, doc = globalThis.document, view = globalThis) {
  if (isThemedConfirmOpen()) return true;
  if (!doc?.querySelectorAll || !view?.getComputedStyle) return false;
  const drawnAt = (el) => Number(view.getComputedStyle(el).zIndex) || 0;
  const ownAt = drawnAt(own);
  return [...doc.querySelectorAll('.modal')].some((el) => el !== own
    && view.getComputedStyle(el).display !== 'none' && drawnAt(el) > ownAt);
}

/** Whether a dialog other than `own`, a `.modal` element, is on screen. */
export function isDialogOpenBesides(own, doc = globalThis.document, view = globalThis) {
  if (isThemedConfirmOpen()) return true;
  if (!doc?.querySelectorAll) return false;
  return [...doc.querySelectorAll('.modal')].some((el) => {
    if (el === own) return false;
    const display = view?.getComputedStyle ? view.getComputedStyle(el).display : el.style?.display;
    return display !== 'none';
  });
}
