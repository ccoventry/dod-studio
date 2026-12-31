// redraw_focus.js — the keyboard's place in a list whose cards are drawn again
// for a change made in one of them, or a take or render that lands
// (detail_pane.js), and the wait for a box being typed in. The new cards are other
// elements, so the control that had the focus is found again by its card's
// place in the list and its own class.

import { ignoreHeldPress } from './dialog_focus.js';
import { afterMove } from './press_wait.js';

/** The caret's place in a text box, or null: a number box or a button has none to read. */
const caretOf = (box) => (box.selectionStart == null ? null : [box.selectionStart, box.selectionEnd]);

/** Where the work goes on when a redraw takes away the button that had the
 *  focus: Reset goes with the narrowed Kill Range, "Use on both" with its line. */
const NEXT_BOX = { '.kr-reset-btn': '.streak-clip-name-input', '.same-highlight-use-btn': '.streak-notes-input' };

/** What finds `el` again among its neighbours, or null when it has no name. */
function selectorOf(el) {
  if (el.id) return `#${el.id}`;
  return el.classList[0] ? `.${el.classList[0]}` : null;
}

// Whether a number box is being typed in, by box: its caret can be neither read nor set.
const typedIn = new WeakMap();

/** Notes the typing in a number box, for a redraw of its card. It goes on until the box
 *  is left or its number is selected. When only the window loses the focus, the box stays
 *  the active one. */
export function followNumberTyping(box) {
  box.addEventListener('input', () => typedIn.set(box, true));
  // It can come after the first digit took the selection's place.
  box.addEventListener('select', () => { if (String(document.getSelection())) typedIn.set(box, false); });
  box.addEventListener('blur', () => { if (document.activeElement !== box) typedIn.delete(box); });
}

/** Whether what is typed next goes on behind the number in `box`. The entered number
 *  counts too: Enter, an arrow key or the window losing the focus enters what was typed. */
export const isTypedOn = (box) => typedIn.get(box) ?? box.value !== box.defaultValue;

/** Where the focus is in `container`, whose cards are `cardSelector`'s; null
 *  with the focus elsewhere. */
function spotIn(container, cardSelector) {
  const active = document.activeElement;
  if (!active || active === container || !container.contains(active)) return null;
  const selector = selectorOf(active);
  if (!selector) return null;
  const card = active.closest(cardSelector);
  return {
    cardAt: card ? [...container.querySelectorAll(cardSelector)].indexOf(card) : null,
    selector,
    at: [...(card ?? container).querySelectorAll(selector)].indexOf(active),
    value: active.value,
    typed: isTypedOn(active),
    caret: caretOf(active),
  };
}

/** Puts the caret of a number box drawn again where it was: behind the number when the
 *  one before was `typed` in (isTypedOn). Else the number is selected, as a Tab into the
 *  box leaves it, so the next digit takes its place. */
export function settleNumberCaret(box, typed) {
  if (!typed) {
    box.select();
    return;
  }
  const number = box.value;
  box.value = '';
  box.value = number;
  typedIn.set(box, true);
}

function focusSpot(container, cardSelector, spot) {
  const place = spot.cardAt === null ? container : container.querySelectorAll(cardSelector)[spot.cardAt];
  const next = NEXT_BOX[spot.selector];
  const same = place?.querySelectorAll(spot.selector)[spot.at];
  const box = same ?? (next && place?.querySelector(next));
  if (!box) return;
  // An Enter still held on the button would write empty lines into the note.
  if (!same) ignoreHeldPress();
  box.focus({ preventScroll: true });
  if (box.type === 'number') settleNumberCaret(box, spot.typed);
  else if (spot.caret && box.value === spot.value) box.setSelectionRange(...spot.caret);
}

/** Runs `redraw`, which draws the cards in `container` again, and puts the
 *  focus and the caret back where they were, unless `redraw` kept them. A
 *  redraw for a box that Tab is leaving waits for the Tab first (afterMove in
 *  press_wait.js). */
export function redrawKeepingFocus(container, cardSelector, redraw) {
  const spot = container && spotIn(container, cardSelector);
  redraw();
  if (spot && !container.contains(document.activeElement)) focusSpot(container, cardSelector, spot);
}

/** Whether `box` holds a number or a name typed but not entered: its highlight gets it, or
 *  all of it, only on Enter or once the box is left. A note is saved with each key. */
const isMidTyping = (box) => ['number', 'text'].includes(box.type) && box.value !== box.defaultValue;

// The boxes a redraw waits for.
const waitedFor = new WeakSet();

/** Whether a box of a card in `container` is being typed in. If so, `redraw` runs once it
 *  is left, unless its card was drawn again by then: only the box the user typed in can
 *  enter what they typed. */
export function waitsForTyping(container, cardSelector, redraw) {
  const box = document.activeElement;
  if (!container?.contains(box) || !box.closest(cardSelector) || !isMidTyping(box)) return false;
  if (waitedFor.has(box)) return true;
  waitedFor.add(box);
  box.addEventListener('blur', () => {
    waitedFor.delete(box);
    // Asked again: the work can be in the next box by then, or in this one again.
    afterMove(() => { if (container.contains(box) && !waitsForTyping(container, cardSelector, redraw)) redraw(); });
  }, { once: true });
  return true;
}
