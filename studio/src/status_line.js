// status_line.js
// The capture footer's status line (#534). It sits beside the batch buttons
// and is clamped to two lines by CSS (#batch-status in styles.css), with the
// whole message in its tooltip. Kept free of anything that needs the page so
// it can be unit tested.

import { placesNow } from './place_names.js';

// Pointers at the log that the capture engine appends to its error text.
// They're right in the log (which gets its own copy of the message), and
// just noise beside the buttons, where the user isn't reading the log.
const LOG_ONLY_SUFFIXES = [
  / — see \[HLAE\] lines above in this log for timing\./g,
  / \(see View Logs for details\)/g,
];

/** `text` as the UI shows it: without the log-only suffixes. */
export function uiStatusText(text) {
  let out = String(text ?? '');
  for (const suffix of LOG_ONLY_SUFFIXES) out = out.replace(suffix, '');
  return out.trim();
}

/** Marks what `el` says now as said by the new look's Clips page in its own words, so it
 *  leaves the line out until it says something else (clips_batch_strip.js). */
export function saidElsewhere(el) {
  if (el?.dataset) el.dataset.saidElsewhere = el.textContent;
}

/** Whether `el` says nothing but what it was marked with, which may have been before the
 *  new look came on and renamed the places in it. */
export const isSaidElsewhere = (el) => !el.textContent || placesNow(el.dataset.saidElsewhere) === el.textContent;

const asShown = (text) => placesNow(uiStatusText(text));

/** Whether `el` still says the `text` that setStatusLine gave it. */
export const isSaying = (el, text) => !!el && placesNow(el.textContent) === asShown(text);

/** Shows `text` in `el`, with the whole of it on hover in case it's clamped. */
export function setStatusLine(el, text) {
  if (!el) return;
  const shown = asShown(text);
  el.textContent = shown;
  el.title = shown;
}
