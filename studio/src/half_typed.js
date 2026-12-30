// half_typed.js
// The text of a box that is read while the player may be typing in it: Render While
// Capturing reads the Custom codec's FFmpeg arguments as a clip lands, and half a word
// must not become a whole batch's setting. Text counts once the box is left, Enter is
// pressed or the typing stops for a moment; until then the box still has its text from
// before.

/** Typing that has stopped this long is done, so a box nobody leaves still counts. */
const PAUSE_MS = 4000;

/** Watches the box at `selector`; the returned function gives its text. */
export function watchTypedBox(selector, { now = Date.now } = {}) {
  const boxNow = () => document.querySelector(selector);
  let before = ''; // the last text that counted
  let last = ''; // the text after the last key
  let typedAt = null; // when that was, null with nothing half-typed
  const done = () => typedAt === null || now() - typedAt >= PAUSE_MS;

  const box = boxNow();
  const start = () => {
    last = boxNow()?.value ?? '';
    typedAt = null;
  };
  box?.addEventListener('focus', start);
  box?.addEventListener('change', start);
  box?.addEventListener('input', () => {
    if (done()) before = last;
    last = boxNow()?.value ?? '';
    typedAt = now();
  });

  return () => {
    const shown = boxNow();
    // A preset fills the box without anybody in it.
    const typing = shown && document.activeElement === shown && !done();
    return (typing ? before : shown?.value ?? '').trim();
  };
}
