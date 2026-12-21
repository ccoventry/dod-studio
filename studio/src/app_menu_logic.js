// app_menu_logic.js
// The menu bar's key decisions (#2060), pure so they are unit-tested: which
// menu Alt + a letter opens, whether the focus is in a text field that keeps
// the letter, and which item the arrows move to. app_menu.js wires them to
// the page.

// Alt + a letter opens a menu, as in most Windows programs (#2060). The menus
// are HTML, not a native Windows menu, so the mnemonics don't come for free.
// Each letter is the first of its menu's label, underlined while Alt is held
// (`body.alt-held` in styles.css), and no letter is used twice.
const ALT_MENU_KEYS = new Map([
  ['f', 'file'],
  ['h', 'help'],
]);

// <input> types that take no typing, so Alt + a letter there still opens a
// menu: a checkbox keeps focus after a click, and must not swallow it.
const NON_TEXT_INPUTS = new Set(['button', 'checkbox', 'radio', 'range', 'color', 'submit', 'reset', 'file', 'image']);

/** The `data-menu` of the menu this keydown opens, or null. Ctrl or Meta with
 *  Alt is never a menu key: Ctrl + Alt is AltGr on many layouts, which types
 *  a letter. */
export function altMenuFor(event) {
  if (!event.altKey || event.ctrlKey || event.metaKey) return null;
  // Chromium's autofill sends keydown events with no key.
  return ALT_MENU_KEYS.get((event.key || '').toLowerCase()) ?? null;
}

/** Whether keys typed into `el` are text, which Alt + a letter is left to. */
export function isTextEntry(el) {
  if (!el) return false;
  if (el.isContentEditable) return true;
  if (el.tagName === 'TEXTAREA') return true;
  return el.tagName === 'INPUT' && !NON_TEXT_INPUTS.has((el.type || 'text').toLowerCase());
}

/** The item `step` places after `current` in `items` (-1 goes back), wrapping
 *  at both ends; the first (or, going back, the last) when none has focus. */
export function menuItemAfter(items, current, step) {
  if (items.length === 0) return null;
  const at = items.indexOf(current);
  if (at < 0) return step > 0 ? items[0] : items[items.length - 1];
  return items[(at + step + items.length) % items.length];
}
