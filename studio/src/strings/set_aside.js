// What a rescan, a split and a repair say of the highlights with work on them
// that they couldn't match (set_aside.js, #1972).

import { counted, plural } from '../plural.js';

/** `rest` of them couldn't be matched in `where`; `holder` names the demo that
 *  keeps their work, null when none does. */
export function restSetAside(rest, where, holder) {
  const head = `The other ${rest} couldn't be matched in ${where}`;
  const [their, them] = [plural(rest, 'its', 'their'), plural(rest, 'it', 'them')];
  return holder
    ? `${head}: ${their} marks and notes stay with ${holder} and come back if a later scan matches ${them}. View Logs lists ${them}.`
    : `${head}; ${their} marks and notes are listed in the activity log (View Logs).`;
}

/** Added to a toast when older work met newer work on `n` highlights and part
 *  of the older was left out; nothing for none. */
export function newerKeptNote(n) {
  return n > 0 ? ` On ${counted(n, 'highlight', 'highlights')} newer work was kept over part of the older; View Logs says what.` : '';
}
