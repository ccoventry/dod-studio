// plural.js: the one way app text picks the singular or the plural word for a
// count (#2302). Text never writes "take(s)": it asks for the word that fits.
// The catalogs in strings/ and the JS that still builds its own log lines use
// it. Rust text has a helper of its own for the same job (#2324, the Rust side
// of #2302).

import { withCommas } from './number_text.js';

/** The word for `n` of a thing: `plural(1, 'take', 'takes')` is 'take', and
 *  any other count (0, 2, 1.5) gets `many`. Pass the number itself, not its
 *  formatted text: `toLocaleString()` can give separators ("1,204") or digits
 *  that aren't ASCII, which don't read back as a number. Format it for the
 *  text separately: `${n.toLocaleString()} ${plural(n, 'file', 'files')}`.
 *  Both forms are passed in, so irregular words ("copy", "copies") need
 *  nothing more. */
export function plural(n, one, many) {
  return Number(n) === 1 ? one : many;
}

/** The count and its word: `counted(3, 'take', 'takes')` is '3 takes',
 *  `counted(1, 'take', 'takes')` is '1 take'. */
export function counted(n, one, many) {
  return `${n} ${plural(n, one, many)}`;
}

/** `counted` with commas in the count: '1 demo', '43,053 demos'. */
export function countedWithCommas(n, one, many) {
  return `${withCommas(n)} ${plural(n, one, many)}`;
}
