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

import { altMenuFor, isTextEntry, menuItemAfter } from './app_menu_logic.js';
import { isAnyDialogOpen } from './themed_confirm.js';

// The keys an open menu keeps from the rest of the page (#2060).
const OPEN_MENU_KEYS = new Set(['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Enter', 'Escape']);

/** Listens for Alt + a menu's letter on `win` and calls `openMenu(name)`,
 *  unless the focus is in a text field or a dialog is up. A dialog's `.modal`
 *  scrim covers the menu bar, so a menu opened there would sit unseen under
 *  it and take the focus off the dialog; the mouse can't reach it there, and
 *  the keys don't either. `dialogOpen` is for tests. While Alt is held
 *  (outside a text field) `doc.body` carries `alt-held`, which underlines the
 *  letters; it goes when Alt is let go, the window loses focus (Alt + Tab
 *  never sends the key-up) or the page is hidden. */
export function startAltMenuKeys({ win, doc, openMenu, dialogOpen = () => isAnyDialogOpen(doc, win) }) {
  const setHeld = (held) => doc.body?.classList.toggle('alt-held', held);
  win.addEventListener('keydown', (e) => {
    if (isTextEntry(doc.activeElement)) return;
    if (e.key === 'Alt') {
      setHeld(true);
      return;
    }
    const menu = altMenuFor(e);
    if (!menu || dialogOpen()) return;
    e.preventDefault();
    openMenu(menu);
  });
  win.addEventListener('keyup', (e) => {
    if (e.key === 'Alt') setHeld(false);
  });
  win.addEventListener('blur', () => setHeld(false));
  doc.addEventListener('visibilitychange', () => setHeld(false));
}

/** While a menu is open it owns the arrows, Enter and Esc. They are heard on
 *  `win` in the capture phase, before any pane's own key handler, and go no
 *  further: the Studio tab's queue and the Demo Analyzer's list listen for
 *  the same keys, and would also move their selection, load a demo, or take
 *  the click that closes the menu (#2060). Enter keeps its default, so the
 *  focused item still clicks. Left and Right do nothing in a menu, but would
 *  fold and unfold the Demo Analyzer's tree. A dialog that comes up over an
 *  open menu (demos opened from Explorer, the window's X) gets the keys: the
 *  menu closes and the key goes on. `openItems()` gives the open menu's items
 *  Up and Down reach, or null when no menu is open; `escape()` closes it, and
 *  `dismiss()` closes it without moving the focus to anything behind the
 *  dialog. `dialogOpen` is for tests. */
export function startOpenMenuKeys({ win, doc, openItems, escape, dismiss, dialogOpen = () => isAnyDialogOpen(doc, win) }) {
  win.addEventListener(
    'keydown',
    (e) => {
      const items = openItems();
      if (!items) return;
      // Any key, since Space would press the focused item too.
      if (dialogOpen()) {
        dismiss();
        return;
      }
      if (!OPEN_MENU_KEYS.has(e.key)) return;
      // Immediate, so a later capture listener on `win` doesn't hear it either.
      e.stopImmediatePropagation();
      if (e.key === 'Escape') {
        escape();
        return;
      }
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      e.preventDefault();
      menuItemAfter(items, doc.activeElement, e.key === 'ArrowDown' ? 1 : -1)?.focus();
    },
    true,
  );
}

/** After an item is picked, or Esc closes a menu the keys opened, the focus
 *  goes back to where it was before the keys opened the menu, as Windows
 *  menus do, rather than staying on the hidden item. Where that place can't
 *  take the focus (the page itself, the usual case), the item lets go of it.
 *  With a menu opened by the mouse (`back` null) the item just lets go. An
 *  item that moved the focus itself (one that opened a dialog) keeps it. */
export function focusAfterPick({ doc, panel, back }) {
  if (!panel.contains(doc.activeElement)) return;
  back?.focus?.();
  if (panel.contains(doc.activeElement)) doc.activeElement.blur?.();
}

export function initAppMenu() {
  const menus = document.querySelectorAll('.menu-dropdown');
  // Where the focus was when a key opened a menu, for Esc to put it back.
  let focusBeforeKeys = null;

  function closeAll() {
    menus.forEach((m) => m.classList.remove('open'));
    focusBeforeKeys = null;
  }

  /** The open menu's own items a key can reach, or null when no menu is
   *  open: Open Recent's submenu rows open on hover and are left out. */
  function openItems() {
    const panel = document.querySelector('.menu-dropdown.open > .menu-dropdown-panel');
    if (!panel) return null;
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
    menuItemAfter(openItems() ?? [], null, 1)?.focus();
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
    const panel = menu.querySelector('.menu-dropdown-panel');
    panel?.addEventListener('click', () => {
      const back = focusBeforeKeys;
      closeAll();
      focusAfterPick({ doc: document, panel, back });
    });
  });

  /** Closes the open menu by a key, the focus going to `back`. */
  function closeByKey(back) {
    const panel = document.querySelector('.menu-dropdown.open > .menu-dropdown-panel');
    closeAll();
    if (panel) focusAfterPick({ doc: document, panel, back });
  }

  document.addEventListener('click', () => closeAll());
  startOpenMenuKeys({
    win: window,
    doc: document,
    openItems,
    escape: () => closeByKey(focusBeforeKeys),
    dismiss: () => closeByKey(null),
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
