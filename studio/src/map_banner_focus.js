// map_banner_focus.js
// Keeps the keyboard where it was when the Maps needed list (map_warnings.js)
// is drawn again, as the Needs attention window's other rows do
// (queue_attention.js): every redraw replaces its buttons.

import { focusBox, ignoreHeldPress } from './dialog_focus.js';

/** The list's button that has the focus, by what tells it from the others
 *  after a redraw, with its row's place; null when the focus is elsewhere. */
function focusedButton(el) {
  const active = document.activeElement;
  if (!active || !el.contains(active)) return null;
  const { id, className, dataset: { key } } = active;
  return { id, className, key, at: [...el.querySelectorAll('.map-row-dismiss')].findIndex((b) => b.dataset.key === key) };
}

/** Runs `redraw`, which fills `el` again, and puts the focus back on the same
 *  button and the table back where it was scrolled to. The × of the row
 *  `hiddenKey`, just pressed, leaves the focus to the next row's ×; any other
 *  button that is gone leaves it to the window's box, so an Enter meant for
 *  it presses nothing. */
export function keepBannerFocus(el, redraw, hiddenKey) {
  const had = focusedButton(el);
  const scrolled = el.querySelector?.('.queue-attention-table-wrap')?.scrollTop;
  redraw();
  const wrap = scrolled ? el.querySelector('.queue-attention-table-wrap') : null;
  if (wrap) wrap.scrollTop = scrolled;
  if (!had) return;
  ignoreHeldPress();
  const same = [...el.querySelectorAll('button')]
    .find((b) => b.id === had.id && b.className === had.className && b.dataset.key === had.key);
  const pressed = had.className === 'map-row-dismiss' && had.key === hiddenKey;
  const next = same ?? (pressed ? [...el.querySelectorAll('.map-row-dismiss')].slice(0, had.at + 1).at(-1) : null);
  // Only a press may scroll the window: a redraw from elsewhere leaves it.
  if (next) next.focus({ preventScroll: !pressed });
  else focusBox(el.closest('.modal'));
}
