// sentence_end.js: the full stop after app text that can bring its own (#2416).
// The catalogs in strings/ use it for a sentence that ends in a clock time.

/** `text` as the end of a sentence. A clock time can bring its own full stop
 *  ("8:27 p.m." in some of Windows' languages), and then gets no second one. */
export function ended(text) {
  return text.endsWith('.') ? text : `${text}.`;
}
