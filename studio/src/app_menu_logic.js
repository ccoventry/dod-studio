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

// An open menu's items are picked by a letter too, as in Windows menus
// (#2060): each item's letter is the first character of its label (the
// `.menu-label` span), underlined while the menu shows its letters
// (styles.css). Taking the letter from the label, rather than a table beside
// it, keeps it right when a label changes at run time (Check for Updates
// reads Update Available once one is out). So the labels are what is picked
// by hand: no two items in one menu may start with the same letter, which
// app_menu_logic.test.js checks for every label each menu can show.

/** The letter that picks a menu item whose label reads `label`: its first
 *  character, lower-cased, or null for an empty label. */
export function accessKeyOf(label) {
  const first = (label ?? '').trim().charAt(0);
  return first ? first.toLowerCase() : null;
}

/** The letter this keydown types in an open menu, lower-cased, or null for
 *  a key that picks nothing (Enter, an arrow, Space, a shortcut with Ctrl or
 *  Meta). Alt + a letter counts, so Alt held from Alt + F on through the
 *  item's letter still picks it; Alt + F and Alt + H stay with the menu bar,
 *  which switches menus on them. */
export function menuLetterFor(event) {
  if (event.ctrlKey || event.metaKey || altMenuFor(event)) return null;
  const key = event.key || '';
  if ([...key].length !== 1 || key.trim() === '') return null;
  return key.toLowerCase();
}

/** The row of `rows` that `letter` picks, or null when none starts with it.
 *  `labelOf(row)` reads a row's label. */
export function rowForLetter(rows, letter, labelOf) {
  return rows.find((row) => accessKeyOf(labelOf(row)) === letter) ?? null;
}

/** The digit that picks the recent-file row at `index` (from 0), as Windows
 *  numbers its recent files: 1 to 9, then 0 for the tenth; null past that. */
export function recentRowKey(index) {
  if (!Number.isInteger(index) || index < 0 || index > 9) return null;
  return String((index + 1) % 10);
}
