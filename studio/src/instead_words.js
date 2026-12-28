// instead_words.js
// Another look's words for some of the app's texts: put into the STRINGS catalog while
// that look is on, so whatever reads the catalog when it draws says them.

import { STRINGS } from './strings.js';

/** Has the catalog say `instead`'s texts, `{ AREA: { KEY: text } }`; the answer puts
 *  the ones before back. */
export function sayInstead(instead) {
  const before = Object.entries(instead).map(([area, texts]) => {
    const was = Object.fromEntries(Object.keys(texts).map((key) => [key, STRINGS[area][key]]));
    Object.assign(STRINGS[area], texts);
    return [area, was];
  });
  return () => before.forEach(([area, was]) => Object.assign(STRINGS[area], was));
}
