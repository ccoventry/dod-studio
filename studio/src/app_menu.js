// app_menu.js — File/Help dropdown menu bar (#122).
//
// Custom in-app dropdowns, not Tauri's native Menu/MenuBuilder — Windows
// renders native menus with system chrome and there's no API to recolor
// them (tauri-apps/tauri#6645 is the closest unresolved upstream issue, for
// the analogous system-tray-menu case), so a native bar would look like
// stock Windows chrome instead of matching the app's theme.
//
// Save Session/Load Session/Check for Updates/View Logs keep the exact ids
// they had before this menu existed (#save-project-btn, #load-project-btn,
// #update-check-btn, #view-logs-btn) — they just moved into a
// .menu-dropdown-panel in index.html. Their click handlers, defined in
// main.js/updater_pane.js, needed no changes at all.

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

/** Listens for Alt + a menu's letter on `win` and calls `openMenu(name)`,
 *  unless the focus is in a text field. While Alt is held (outside a text
 *  field) `doc.body` carries `alt-held`, which underlines the letters; it
 *  goes when Alt is let go, the window loses focus (Alt + Tab never sends the
 *  key-up) or the page is hidden. */
export function startAltMenuKeys({ win, doc, openMenu }) {
  const setHeld = (held) => doc.body?.classList.toggle('alt-held', held);
  win.addEventListener('keydown', (e) => {
    if (isTextEntry(doc.activeElement)) return;
    if (e.key === 'Alt') {
      setHeld(true);
      return;
    }
    const menu = altMenuFor(e);
    if (!menu) return;
    e.preventDefault();
    openMenu(menu);
  });
  win.addEventListener('keyup', (e) => {
    if (e.key === 'Alt') setHeld(false);
  });
  win.addEventListener('blur', () => setHeld(false));
  doc.addEventListener('visibilitychange', () => setHeld(false));
}

export function initAppMenu() {
  const menus = document.querySelectorAll('.menu-dropdown');
  // Where the focus was when a key opened a menu, for Esc to put it back.
  let focusBeforeKeys = null;

  function closeAll() {
    menus.forEach((m) => m.classList.remove('open'));
    focusBeforeKeys = null;
  }

  /** The open menu's own items a key can reach: Open Recent's submenu rows
   *  open on hover and are left out. */
  function openItems() {
    const panel = document.querySelector('.menu-dropdown.open > .menu-dropdown-panel');
    if (!panel) return [];
    return [...panel.querySelectorAll(':scope > button.menu-dropdown-item')].filter((b) => !b.disabled);
  }

  function openByKey(name) {
    const menu = document.querySelector(`.menu-dropdown[data-menu="${name}"]`);
    if (!menu) return;
    if (!menu.classList.contains('open')) {
      // Alt + H with File already open from the keys keeps where the
      // focus was before File, not File's item.
      const before = focusBeforeKeys ?? document.activeElement;
      closeAll();
      focusBeforeKeys = before;
      menu.classList.add('open');
    }
    // The first item takes focus, so Enter or the arrows go on from the keys.
    menuItemAfter(openItems(), null, 1)?.focus();
  }

  menus.forEach((menu) => {
    const btn = menu.querySelector('.menu-dropdown-btn');
    btn?.addEventListener('click', (e) => {
      e.stopPropagation();
      const isOpen = menu.classList.contains('open');
      closeAll();
      menu.classList.toggle('open', !isOpen);
    });
    // Standard menu-bar behaviour: once any menu is open via a click,
    // moving the mouse onto a sibling menu's button switches which one is
    // open, rather than requiring a second click.
    btn?.addEventListener('mouseenter', () => {
      if (menu.classList.contains('open')) return;
      const anotherIsOpen = [...menus].some((m) => m !== menu && m.classList.contains('open'));
      if (anotherIsOpen) {
        closeAll();
        menu.classList.add('open');
      }
    });
    // Any click inside the panel — including on an item — closes the menu
    // after the item's own listener (registered elsewhere) has run.
    menu.querySelector('.menu-dropdown-panel')?.addEventListener('click', () => closeAll());
  });

  document.addEventListener('click', () => closeAll());
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      const back = focusBeforeKeys;
      closeAll();
      back?.focus?.();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const items = openItems();
    if (items.length === 0) return;
    e.preventDefault();
    menuItemAfter(items, document.activeElement, e.key === 'ArrowDown' ? 1 : -1)?.focus();
  });
  startAltMenuKeys({ win: window, doc: document, openMenu: openByKey });

  const aboutModal = document.querySelector('#about-modal');
  document.querySelector('#about-menu-btn')?.addEventListener('click', () => {
    if (aboutModal) aboutModal.style.display = 'flex';
  });
  document.querySelector('#about-modal-close-btn')?.addEventListener('click', () => {
    if (aboutModal) aboutModal.style.display = 'none';
  });
}
