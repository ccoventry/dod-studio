// plural.js: the one way app text picks the singular or the plural word for a
// count (#2302). Text never writes "take(s)": it asks for the word that fits.
// The catalogs in strings/ and the JS that still builds its own log lines use
// it; the Rust side has `native::utils::plural`.

/** The word for `n` of a thing: `plural(1, 'take', 'takes')` is 'take', and
 *  any other count (0, 2, 1.5) gets `many`. `n` may be a number or a numeric
 *  string; a formatted one with separators ("1,204") counts as many. Both
 *  forms are passed in, so irregular words ("copy", "copies") need nothing
 *  more. */
export function plural(n, one, many) {
  return Number(n) === 1 ? one : many;
}

/** The count and its word: `counted(3, 'take', 'takes')` is '3 takes',
 *  `counted(1, 'take', 'takes')` is '1 take'. */
export function counted(n, one, many) {
  return `${n} ${plural(n, one, many)}`;
}
