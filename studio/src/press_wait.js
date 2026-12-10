// press_wait.js
// Waits for a mouse press under way to end, its click included. A click that
// brings the window to the front also starts the look at the queue's files
// (demo_file_recheck.js); when that redraws the queue between the press and
// the release, the button under the pointer is replaced and never gets its
// click.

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
