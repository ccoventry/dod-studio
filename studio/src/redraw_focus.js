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

// The number boxes whose caret stands behind the number, where typing goes on.
const caretBehind = new WeakSet();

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
    typed: active.value !== active.defaultValue || caretBehind.has(active),
    caret: caretOf(active),
  };
}

/** The caret of a number box, which can be neither read nor set: a Tab into it
 *  selects the number, so the next digit takes its place; after Enter or an
 *  arrow key (`typed`) typing goes on behind it, also when the list is drawn
 *  once more, until the box is left. The window losing the focus isn't leaving
 *  it: the box is still the active one then. */
function settleNumberCaret(box, typed) {
  if (!typed) {
    box.select();
    return;
  }
  const number = box.value;
  box.value = '';
  box.value = number;
  caretBehind.add(box);
  box.addEventListener('blur', () => { if (document.activeElement !== box) caretBehind.delete(box); });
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
