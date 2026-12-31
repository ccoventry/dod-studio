// pop_ups.js
// The words of today's windows that read badly in the new look: an alarm where a
// question will do, or a picture letter in every line. Their look is pop_ups.css's
// alone. The page's texts carry their key in `data-str`, and the names a screen reader
// says in `data-str-aria-label` (apply_strings.js), so a word is swapped by key while the
// look is on, and today's is written back on hide.

import { STRINGS } from './strings.js';

/** `catalog`'s text for a `data-str` key ("AREA.NAME"), or undefined. */
export function wordsFor(key, catalog) {
  const [area, name] = key.split('.');
  return catalog[area]?.[name];
}

/** Writes `catalog`'s words into each of `parts` that has words of its own in the new
 *  look; the others are left alone, since a window may have filled them in since. */
function write(parts, catalog) {
  for (const part of parts) {
    if (wordsFor(part.dataset.str, STRINGS.POP_UPS) !== undefined) part.textContent = wordsFor(part.dataset.str, catalog);
  }
}

/** The same for the names a screen reader says, which must hold the words on screen. */
function writeNames(parts, catalog) {
  for (const part of parts) {
    const key = part.dataset.strAriaLabel;
    if (wordsFor(key, STRINGS.POP_UPS) !== undefined) part.setAttribute('aria-label', wordsFor(key, catalog));
  }
}

const partsOf = (selector) => document.querySelectorAll(`${selector} [data-str]`);
const namedPartsOf = (selector) => document.querySelectorAll(`${selector} [data-str-aria-label]`);

/** @returns {{ show: () => void, hide: () => void }} */
export function createPopUps() {
  let observer = null;

  function show() {
    if (observer) return;
    write(partsOf('.modal'), STRINGS.POP_UPS);
    writeNames(namedPartsOf('.modal'), STRINGS.POP_UPS);
    // The window about an open game is worded for a preview or for a batch as it
    // opens, key and text both (guarded_launch.js).
    observer = new MutationObserver((changes) => write(changes.map((change) => change.target), STRINGS.POP_UPS));
    partsOf('#process-detector-modal').forEach((part) => observer.observe(part, { attributeFilter: ['data-str'] }));
  }

  function hide() {
    if (!observer) return;
    observer.disconnect();
    observer = null;
    write(partsOf('.modal'), STRINGS);
    writeNames(namedPartsOf('.modal'), STRINGS);
  }

  return { show, hide };
}
