// toast_time.js
// How long a toast that has to be read stays up. Toasts don't pause under the
// pointer, so one with several sentences of advice needs longer than one that
// says a thing happened.

/** The shortest time: one sentence, noticed late. */
const SHORTEST_MS = 8000;

/** A slow reader's time for one character, demo names included. */
const MS_PER_CHARACTER = 65;

/** How long to show `text` so it can be read to its end. */
export function toastReadMs(text) {
  return Math.max(SHORTEST_MS, String(text).length * MS_PER_CHARACTER);
}
