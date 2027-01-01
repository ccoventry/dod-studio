// press_wait.js
// Waits for a mouse press under way to end, its click included. A click that
// brings the window to the front also starts the look at the queue's files
// (demo_file_recheck.js); when that redraws the queue between the press and
// the release, the button under the pointer is replaced and never gets its
// click. afterMove() is the same for a box that is left: a press elsewhere is
// what leaves it.

/** The longest wait: a release can get lost (let go over another window). */
const LIMIT_MS = 2000;

/**
 * Follows the presses on `target` (the window).
 * @returns {() => Promise<void>} resolves at once when nothing is pressed,
 *   else once it was let go and its click has run, or after `limitMs`.
 */
export function createPressWait(target, { limitMs = LIMIT_MS } = {}) {
  let pressed = false;
  let waiting = [];
  const letGo = () => {
    pressed = false;
    const done = waiting;
    waiting = [];
    // The click comes right after the release, before any timer.
    setTimeout(() => done.forEach((resolve) => resolve()), 0);
  };
  target.addEventListener('pointerdown', () => { pressed = true; }, true);
  target.addEventListener('pointerup', letGo, true);
  target.addEventListener('pointercancel', letGo, true);
  return async () => {
    if (!pressed) return;
    await new Promise((resolve) => {
      waiting.push(resolve);
      setTimeout(resolve, limitMs);
    });
  };
}

/** Runs `redraw` once the key or press that left a box is over: a redraw in the middle
 *  takes away the box a Tab goes to, or the button before its click. */
export function afterMove(redraw) {
  if (!document.querySelector(':active')) {
    setTimeout(redraw);
    return;
  }
  const ends = ['pointerup', 'pointercancel', 'click'];
  const over = () => {
    ends.forEach((kind) => document.removeEventListener(kind, over, true));
    setTimeout(redraw);
  };
  ends.forEach((kind) => document.addEventListener(kind, over, true));
}
