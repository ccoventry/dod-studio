// row_menu.js
// A right-click menu for the rows of a list (#1111). The list is listened to,
// not its rows, so a list that is drawn again keeps its menu, and a page only
// says which element is a row and what its menu holds.

import { isTextEntry } from './app_menu_logic.js';
import { createContextMenu } from './context_menu.js';

/** How long after a menu key's keydown the contextmenu event that it raises can come. */
const SAME_KEY_PRESS_MS = 600;

/** Gap between what has the focus and a menu opened by key under it. */
const BELOW_FOCUS_PX = 4;

/** Whether a keydown is the Menu key or Shift+F10. */
export const isMenuKey = (e) => e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10');

/** Opens the menu of `row`, or of nothing, as the Menu key in it does: for a list
 *  whose cursor is drawn rather than focused. */
export function askRowMenu(row) {
  if (!row) return;
  row.focus({ preventScroll: true });
  row.dispatchEvent(new KeyboardEvent('keydown', { key: 'ContextMenu', bubbles: true, cancelable: true }));
}

/**
 * Gives the rows of `list` a menu: on a right click, and on the Menu key or
 * Shift+F10 with the focus in a row. The row is outlined while it is open. A
 * text box in a row is left out: there both belong to the text.
 * @param {Element} list  what holds the rows
 * @param {string} selector  a row; of one row inside another, the inner one is meant
 * @param {(row: Element) => ({ label: string, items: Array } | null)} menuOf
 *   the row's menu (context_menu.js's `open`, its `onClose` included), or null
 *   for a row without one
 */
export function startRowMenu(list, selector, menuOf) {
  const menu = createContextMenu();
  let keyAt = -Infinity;

  function open(e, at, byKey) {
    const row = isTextEntry(e.target) ? null : e.target.closest(selector);
    const spec = row && menuOf(row);
    if (!spec) return false;
    e.preventDefault();
    row.classList.add('context-target');
    menu.open({
      ...spec, at, focusFirst: byKey,
      onClose() {
        row.classList.remove('context-target');
        spec.onClose?.();
      },
    });
    return true;
  }

  list.addEventListener('contextmenu', (e) => {
    // The menu key's own, which its keydown has answered.
    if (performance.now() - keyAt < SAME_KEY_PRESS_MS) e.preventDefault();
    else open(e, { x: e.clientX, y: e.clientY }, false);
  });
  list.addEventListener('keydown', (e) => {
    if (!isMenuKey(e)) return;
    const box = e.target.getBoundingClientRect();
    if (open(e, { x: box.left, y: box.bottom + BELOW_FOCUS_PX }, true)) keyAt = performance.now();
  });
}
