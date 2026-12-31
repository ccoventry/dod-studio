// open_hint.js
// The one line over the new look's highlights and clips that says a press on one shows
// more. It goes for good, on this PC, once the first was opened: after that the row's own
// look under the pointer says it.

import { el } from './shell_nodes.js';

/** Where `what` was opened before is kept: the page's own, as it is about no project. */
const keyOf = (what) => `dodstudio.opened.${what}`;

function wasOpened(what) {
  try { return localStorage.getItem(keyOf(what)) !== null; } catch { return false; }
}

function keepOpened(what) {
  try { localStorage.setItem(keyOf(what), '1'); } catch { /* storage unavailable: said again next time */ }
}

/**
 * @param {string} what  whose hint it is, `clip` or `highlight`
 * @param {string} className
 * @param {string} text
 * @returns {{ node: HTMLElement, refresh: (count: number) => void, opened: () => void }}
 *   refresh() with how many there are to open; opened() once one was.
 */
export function createOpenHint(what, className, text) {
  let over = wasOpened(what);
  const node = el('p', className, text);
  node.hidden = true;
  return {
    node,
    refresh(count) { node.hidden = over || count === 0; },
    opened() {
      node.hidden = true;
      if (over) return;
      over = true;
      keepOpened(what);
    },
  };
}
