// sentence_end.js: the full stop of a sentence that ends in text from elsewhere.

/** `text` as the end of a sentence. A date or a clock time can bring its own
 *  full stop ("8:27 p.m.", "2027. 01. 15." in some of Windows' languages),
 *  and then gets no second one. */
export const ended = (text) => (text.endsWith('.') ? text : `${text}.`);
