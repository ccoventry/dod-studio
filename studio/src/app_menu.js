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

import { altMenuFor, isTextEntry, menuItemAfter, menuLetterFor, rowForLetter } from './app_menu_logic.js';
import { isAnyDialogOpen } from './themed_confirm.js';

// The keys an open menu keeps from the rest of the page (#2060).
const OPEN_MENU_KEYS = new Set(['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Enter', 'Escape']);

// On an open menu the keys have worked: it underlines its items' letters
// (styles.css), as a Windows menu opened from the keyboard does (#2060).
const MENU_KEYS_CLASS = 'menu-keys';

// On Open Recent's row while the keys hold its submenu open (#2060).
const SUBMENU_OPEN_CLASS = 'submenu-open';

/** Sent on a `.menu-dropdown` each time it opens, from a click, the mouse
 *  moving over from the other open menu, or Alt + its letter, so a menu's
 *  contents can be brought up to date however it was opened (#2060). */
export const MENU_OPEN_EVENT = 'menuopen';

/** The `data-` key (`data-opens-page`) on a `.menu-dropdown` that is a page in the
 *  new look (page_shell.js): its key sends MENU_OPEN_EVENT and opens no menu, and the
 *  arrows and the mouse pass it by. */
export const PAGE_MENU = 'opensPage';

const isPageMenu = (menu) => menu.dataset?.[PAGE_MENU] !== undefined;

/** Writes `text` as a menu item's label: into its `.menu-label` span, whose
 *  first letter is the item's key in the open menu, never over the item,
 *  which would take the span and the key with it (#2060). Throws when the
 *  item has no label span, so a broken item is found at once rather than
 *  losing its key unseen. */
export function setMenuItemLabel(item, text) {
  const label = item.querySelector(':scope > .menu-label');
  if (!label) throw new Error(`menu item #${item.id} has no .menu-label span`);
  label.textContent = text;
}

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

/** While a menu is open it owns the arrows, Enter, Esc and the item letters.
 *  They are heard on `win` in the capture phase, before any pane's own key
 *  handler, and go no further: the Studio tab's queue and the Demo
 *  Analyzer's list listen for the same keys, and would also move their
 *  selection, load a demo, or take the click that closes the menu, and Left
 *  and Right would fold and unfold the Demo Analyzer's tree (#2060).
 *  Up and Down move through the open level's items, skipping greyed ones;
 *  Right or Enter on a submenu's row opens it, Left or Esc in a submenu goes
 *  back to its row, and Esc elsewhere closes the menu. Anywhere else Right
 *  opens the next menu and Left the one before (File to Help and back,
 *  wrapping round), as Windows menus do; inside a submenu that is Right on
 *  any of its items, which have no submenu of their own. Enter on any other
 *  item keeps its default, so the focused item clicks. So does Enter on a
 *  menu's own button (File or Help), which closes that menu or switches to
 *  it, as Space does. With the focus anywhere else (an empty Open Recent's
 *  own row, or a page control), Enter does nothing, rather than clicking
 *  whatever holds the focus. Space with the focus outside the menus does
 *  nothing either: the mouse moving to the other menu gives a page control the
 *  focus back while a menu is still open, and Space would press it. A space
 *  typed into a text field stays the field's. A letter picks the item it starts
 *  (`rowForLetter`), however the menu was opened: a greyed item's letter
 *  does nothing, a submenu's opens it, and a letter no item starts does
 *  nothing. A letter typed into a text field stays the field's.
 *  A dialog that comes up over a menu left open (a session opened from
 *  Explorer while File is open, the window's X) closes it at the first key,
 *  any key at all, since Space would press the focused item too; the key
 *  then goes on to the dialog. The focus is not put back, and a focus left
 *  on a menu's button or item lets go, so neither Enter nor Space can open
 *  the menu again or click a control behind the dialog; `dialogOpen` is for
 *  tests, as in startAltMenuKeys.
 *
 *  `menu` is the open menu as the keys see it: `rows()` gives the open
 *  level's rows (a submenu's, while one is open from the keys), or null when
 *  no menu is open; `labelOf(row)` reads a row's label; `close()` closes the
 *  menu, puts the focus back after the keys worked it (focusAfterPick) and
 *  takes it off the button of a menu the mouse opened (letGoOfMenuButton);
 *  `closeForDialog()` closes it and leaves the focus where it is;
 *  `openSubmenu(row)` opens a submenu's row and says whether it did;
 *  `leaveSubmenu()` closes an open submenu and says whether there was one;
 *  `switchMenu(step)` opens the next menu (1) or the one before (-1) as
 *  Alt + its letter does;
 *  `keysUsed()` marks the menu as worked from the keys, so it shows its
 *  letters and puts the focus back after a pick. */
export function startOpenMenuKeys({ win, doc, menu, dialogOpen = () => isAnyDialogOpen(doc, win) }) {
  win.addEventListener(
    'keydown',
    (e) => {
      const rows = menu.rows();
      if (!rows) return;
      if (dialogOpen()) {
        const active = doc.activeElement;
        menu.closeForDialog();
        if (isInMenu(active)) active.blur?.();
        return;
      }
      const letter = isTextEntry(doc.activeElement) ? null : menuLetterFor(e);
      if (isSpaceOutsideMenu(e, doc.activeElement)) {
        e.stopImmediatePropagation();
        e.preventDefault();
        return;
      }
      if (!letter && !OPEN_MENU_KEYS.has(e.key)) return;
      // Immediate, so a later capture listener on `win` doesn't hear it either.
      e.stopImmediatePropagation();
      if (e.key === 'Escape') {
        if (!menu.leaveSubmenu()) menu.close();
        return;
      }
      menu.keysUsed();
      if (letter) {
        // No default either: in WebView2 an Alt + letter nothing takes dings.
        e.preventDefault();
        pickByLetter(rows, letter, menu);
        return;
      }
      openMenuKey({ e, rows, doc, menu });
    },
    true,
  );
}

/** Whether a right click or menu key on `target` is in the open menu, `panel`, or in
 *  a right-click menu (context_menu.js) over one of its lines. Windows raises a Menu
 *  key's own event as the key comes up, on the item that its key down focused. */
export function isInOpenMenu(target, panel) {
  return !!panel?.contains(target) || !!target?.closest?.('.context-menu');
}

/** Whether `el` is a menu's own button or inside a menu's panel. */
function isInMenu(el) {
  return !!el?.closest?.('.menu-dropdown');
}

/** Whether `e` is Space with the focus, `active`, outside the menus and not in
 *  a text field: the open menu keeps it from pressing a control behind it.
 *  Alt + Space stays Windows' own window menu. */
function isSpaceOutsideMenu(e, active) {
  return e.key === ' ' && !e.altKey && !isInMenu(active) && !isTextEntry(active);
}

/** Whether `el` is a menu's own button, File or Help. */
function isMenuButton(el) {
  return !!el?.classList?.contains('menu-dropdown-btn');
}

/** Runs the item `letter` picks in `rows`: opens it when it is a submenu's
 *  row, else clicks it. A greyed item, or no item, does nothing. */
function pickByLetter(rows, letter, menu) {
  const row = rowForLetter(rows, letter, menu.labelOf);
  if (!row || row.disabled) return;
  if (!menu.openSubmenu(row)) row.click();
}

/** What an arrow or Enter does in an open menu (see startOpenMenuKeys). */
function openMenuKey({ e, rows, doc, menu }) {
  const focused = rows.includes(doc.activeElement) ? doc.activeElement : null;
  if (e.key === 'Enter') {
    if (focused ? menu.openSubmenu(focused) : !isMenuButton(doc.activeElement)) e.preventDefault();
    return;
  }
  e.preventDefault();
  if (e.key === 'ArrowLeft') {
    if (!menu.leaveSubmenu()) menu.switchMenu(-1);
  } else if (e.key === 'ArrowRight') {
    if (!(focused && menu.openSubmenu(focused))) menu.switchMenu(1);
  } else {
    const enabled = rows.filter((row) => !row.disabled);
    menuItemAfter(enabled, doc.activeElement, e.key === 'ArrowDown' ? 1 : -1)?.focus();
  }
}

/** After an item is picked, or Esc closes a menu the keys opened, the focus
 *  goes back to where it was before the keys first worked the menu, as Windows
 *  menus do, rather than staying on the hidden item. Where that place can't
 *  take the focus (the page itself, the usual case), the item lets go of it.
 *  With a menu the mouse opened and the keys never worked (`back` null) the
 *  item just lets go. An item that moved the focus itself (one that opened a
 *  dialog) keeps it. */
export function focusAfterPick({ doc, panel, back }) {
  if (!panel.contains(doc.activeElement)) return;
  back?.focus?.();
  if (panel.contains(doc.activeElement)) doc.activeElement.blur?.();
}

/** After Esc closes a menu the mouse opened (`openedByMouse`), a menu's own
 *  button that still holds the focus (File or Help, from the click) lets go
 *  of it: the key just pressed would otherwise have the browser draw its focus
 *  ring round the button (#2301). A button reached with Tab, whose menu opened
 *  from Enter or Space, keeps the focus and its ring. */
export function letGoOfMenuButton({ doc, openedByMouse }) {
  if (openedByMouse && isMenuButton(doc.activeElement)) doc.activeElement.blur?.();
}

export function initAppMenu() {
  const menus = document.querySelectorAll('.menu-dropdown');
  // Where the focus was when the keys first worked a menu, for Esc or a pick
  // to put it back.
  let focusBeforeKeys = null;
  // Whether the mouse opened the open menu, for Esc to take the focus off its
  // button (#2301).
  let openedByMouse = false;

  function closeAll() {
    menus.forEach((m) => {
      m.classList.remove('open', MENU_KEYS_CLASS);
      m.querySelectorAll(`.${SUBMENU_OPEN_CLASS}`).forEach((sub) => sub.classList.remove(SUBMENU_OPEN_CLASS));
    });
    focusBeforeKeys = null;
    openedByMouse = false;
  }

  const openPanel = () => document.querySelector('.menu-dropdown.open > .menu-dropdown-panel');
  const openSubmenuRow = () => openPanel()?.querySelector(`:scope > .menu-submenu.${SUBMENU_OPEN_CLASS}`) ?? null;

  /** The rows of the open menu's level the keys work in, greyed ones
   *  included, or null when no menu is open. A submenu is that level only
   *  while the keys hold it open: one the mouse shows on hover is not. */
  function openRows() {
    const panel = openPanel();
    if (!panel) return null;
    const level = openSubmenuRow()?.querySelector(':scope > .menu-submenu-panel') ?? panel;
    return [...level.querySelectorAll(':scope > .menu-dropdown-item')];
  }

  /** The first time the keys work a menu (the mouse opened it, or Alt + F),
   *  remembers where the focus was. A menu's own button counts as the page:
   *  the focus goes back to no control, not to File. */
  function keysUsed() {
    openPanel()?.parentElement.classList.add(MENU_KEYS_CLASS);
    if (focusBeforeKeys) return;
    const active = document.activeElement;
    focusBeforeKeys = !active || active.closest?.('.menu-dropdown') ? document.body : active;
  }

  function openSubmenu(row) {
    if (!row?.classList?.contains('menu-submenu')) return false;
    row.classList.add(SUBMENU_OPEN_CLASS);
    const enabled = (openRows() ?? []).filter((r) => !r.disabled);
    // An empty list has no item to take the focus: the submenu's own row
    // takes it, so the focus leaves the File item that had it and Enter
    // can't click that (#2060).
    (menuItemAfter(enabled, null, 1) ?? row).focus();
    return true;
  }

  /** The mouse moving onto another item of the menu closes a submenu the
   *  keys opened, as in Windows. Where the keys were working in it, they go
   *  on from the item under the mouse (the submenu's row when that item is
   *  greyed): a focus left inside the submenu would keep it showing
   *  (styles.css). */
  function leaveSubmenuForMouse(hovered) {
    const row = openSubmenuRow();
    if (!row) return;
    row.classList.remove(SUBMENU_OPEN_CLASS);
    if (row.contains(document.activeElement)) (hovered.disabled ? row : hovered).focus();
  }

  function leaveSubmenu() {
    const row = openSubmenuRow();
    if (!row) return false;
    row.classList.remove(SUBMENU_OPEN_CLASS);
    row.focus();
    return true;
  }

  function showMenu(menu) {
    if (!isPageMenu(menu)) menu.classList.add('open');
    menu.dispatchEvent(new Event(MENU_OPEN_EVENT));
  }

  function openByKey(name) {
    const menu = document.querySelector(`.menu-dropdown[data-menu="${name}"]`);
    if (!menu) return;
    if (isPageMenu(menu)) {
      closeOpenMenu(focusBeforeKeys);
      showMenu(menu);
      return;
    }
    if (!menu.classList.contains('open')) {
      // Alt + H with File already open from the keys keeps where the
      // focus was before File, not File's item. With File open from the
      // mouse, the focus the click gave File's button counts as the page, so
      // Esc puts it nowhere, not back on File (#2301).
      const active = document.activeElement;
      const before = focusBeforeKeys ?? (openedByMouse && isMenuButton(active) ? document.body : active);
      closeAll();
      focusBeforeKeys = before;
      showMenu(menu);
    }
    menu.classList.add(MENU_KEYS_CLASS);
    // Alt + F again from inside Open Recent starts over at File's own items.
    menu.querySelectorAll(`.${SUBMENU_OPEN_CLASS}`).forEach((sub) => sub.classList.remove(SUBMENU_OPEN_CLASS));
    // The first item takes focus, so Enter or the arrows go on from the keys.
    menuItemAfter((openRows() ?? []).filter((r) => !r.disabled), null, 1)?.focus();
  }

  /** Opens the menu `step` places along the bar from the open one, wrapping
   *  round, as Alt + its letter does: underlines shown, its first item
   *  focused. */
  function switchMenu(step) {
    const list = [...menus].filter((m) => !isPageMenu(m));
    const open = list.find((m) => m.classList.contains('open'));
    if (open) openByKey(menuItemAfter(list, open, step).dataset.menu);
  }

  menus.forEach((menu) => {
    const btn = menu.querySelector('.menu-dropdown-btn');
    btn?.addEventListener('click', (e) => {
      e.stopPropagation();
      const isOpen = menu.classList.contains('open');
      closeAll();
      if (isOpen) return;
      showMenu(menu);
      // Enter or Space on a button reached with Tab clicks it too, with no
      // pointer press: `detail` counts only those.
      openedByMouse = e.detail > 0;
    });
    // Standard menu-bar behaviour: once any menu is open via a click,
    // moving the mouse onto a sibling menu's button switches which one is
    // open, rather than requiring a second click.
    btn?.addEventListener('mouseenter', () => {
      if (menu.classList.contains('open')) return;
      const anotherIsOpen = [...menus].some((m) => m !== menu && m.classList.contains('open'));
      if (anotherIsOpen) {
        // The keys may have left the focus on an item of the menu that hides
        // here: it goes back to where it was before them, rather than stay on
        // a hidden item, which Space could press.
        // The switched-to menu counts as opened the way the first one was, so
        // a File reached with Tab keeps its focus on Esc (closeAll resets the
        // flag, so it is read first).
        const byMouse = openedByMouse;
        closeOpenMenu(focusBeforeKeys);
        showMenu(menu);
        openedByMouse = byMouse;
      }
    });
    // Any click inside the panel — including on an item — closes the menu
    // after the item's own listener (registered elsewhere) has run.
    const panel = menu.querySelector('.menu-dropdown-panel');
    panel?.querySelectorAll(':scope > .menu-dropdown-item:not(.menu-submenu)').forEach((item) => {
      item.addEventListener('mouseenter', () => leaveSubmenuForMouse(item));
    });
    panel?.addEventListener('click', () => {
      const back = focusBeforeKeys;
      closeAll();
      focusAfterPick({ doc: document, panel, back });
    });
  });

  /** Closes the open menu; a focus on one of its items goes to `back`. */
  function closeOpenMenu(back) {
    const panel = openPanel();
    closeAll();
    if (panel) focusAfterPick({ doc: document, panel, back });
  }

  document.addEventListener('click', () => closeAll());
  // A right click elsewhere sends no click, and may open a menu of its own. So
  // may the Menu key and Shift+F10, whose own `contextmenu` event comes as the
  // key is let go: a row's menu has the focus by then, and the check here
  // would leave File open under it.
  const closeFromElsewhere = (e) => {
    if (!isInOpenMenu(e.target, openPanel())) closeAll();
  };
  document.addEventListener('contextmenu', closeFromElsewhere, true);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) closeFromElsewhere(e);
  }, true);
  startOpenMenuKeys({
    win: window,
    doc: document,
    menu: {
      rows: openRows,
      labelOf: (row) => row.querySelector(':scope > .menu-label')?.textContent ?? '',
      close: () => {
        const byMouse = openedByMouse;
        closeOpenMenu(focusBeforeKeys);
        letGoOfMenuButton({ doc: document, openedByMouse: byMouse });
      },
      closeForDialog: closeAll,
      openSubmenu,
      leaveSubmenu,
      switchMenu,
      keysUsed,
    },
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
