// wrap_file_name.js: where a file's name in a narrow column goes on to its next line.

/** `node`'s file name with a place to wrap after each `_`: a name is one word to
 *  the browser, which would cut it wherever the line ends. */
export function wrapAtUnderscores(node) {
  const parts = node.textContent.split(/(?<=_)/);
  node.replaceChildren(...parts.flatMap((part, i) => (i ? [document.createElement('wbr'), part] : [part])));
}
