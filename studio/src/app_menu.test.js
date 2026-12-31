import { describe, it, expect, vi } from 'vitest';
import { focusAfterPick, isInOpenMenu, letGoOfMenuButton, setMenuItemLabel, startAltMenuKeys, startOpenMenuKeys } from './app_menu.js';

/** A key event as the page gets it: Node has Event but no KeyboardEvent. */
function key(type, init) {
  return Object.assign(new Event(type, { cancelable: true }), { altKey: false, ctrlKey: false, metaKey: false, ...init });
}

/** A window and document that take listeners, and a body whose classes can
 *  be read back. */
function page(activeElement = null, dialogOpen = undefined) {
  const classes = new Set();
  const doc = new EventTarget();
  doc.activeElement = activeElement;
  doc.body = { classList: { toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)) } };
  const win = new EventTarget();
  const openMenu = vi.fn();
  startAltMenuKeys({ win, doc, openMenu, dialogOpen });
  return { win, doc, openMenu, held: () => classes.has('alt-held') };
}

describe('Alt + a letter opens a menu (#2060)', () => {
  it('Alt + F opens the menu and keeps the key from the page', () => {
    const { win, openMenu } = page();
    const event = key('keydown', { key: 'f', altKey: true });
    win.dispatchEvent(event);
    expect(openMenu).toHaveBeenCalledWith('file');
    expect(event.defaultPrevented).toBe(true);
  });

  it('a text field keeps Alt + F, and shows no underline', () => {
    const { win, openMenu, held } = page({ tagName: 'INPUT', type: 'text' });
    win.dispatchEvent(key('keydown', { key: 'Alt', altKey: true }));
    const event = key('keydown', { key: 'f', altKey: true });
    win.dispatchEvent(event);
    expect(openMenu).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
    expect(held()).toBe(false);
  });

  it('Alt + F opens nothing while a dialog is up, since the menu would open under it', () => {
    const { win, openMenu } = page(null, () => true);
    const event = key('keydown', { key: 'f', altKey: true });
    win.dispatchEvent(event);
    expect(openMenu).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
  });

  it('the letters are underlined while Alt is held, until it is let go', () => {
    const { win, held } = page();
    win.dispatchEvent(key('keydown', { key: 'Alt', altKey: true }));
    expect(held()).toBe(true);
    win.dispatchEvent(key('keyup', { key: 'Alt' }));
    expect(held()).toBe(false);
  });

  it('the underline goes when the window loses focus or the page is hidden, with no key-up', () => {
    const { win, doc, held } = page();
    win.dispatchEvent(key('keydown', { key: 'Alt', altKey: true }));
    win.dispatchEvent(new Event('blur'));
    expect(held()).toBe(false);
    win.dispatchEvent(key('keydown', { key: 'Alt', altKey: true }));
    doc.dispatchEvent(new Event('visibilitychange'));
    expect(held()).toBe(false);
  });
});

/** A row of an open menu as the keys see it. */
function row(label, { disabled = false, submenu = false } = {}) {
  return { label, disabled, submenu, click: vi.fn(), focus: vi.fn() };
}

/** An element in a menu: its own button (File or Help) or an item in its
 *  panel, as `closest` and `classList` find them. */
function menuThing(where) {
  return {
    closest: (sel) => (sel === '.menu-dropdown' ? {} : null),
    classList: { contains: (name) => where === 'button' && name === 'menu-dropdown-btn' },
  };
}

/** A window with a menu's keys started on it and a list's own key handler
 *  after them, as master_pane.js and analyzer_browser.js add theirs. The
 *  menu is File's top level (`rows`), with Open Recent as its submenu row,
 *  until `inSubmenu` says the keys opened that. `dialogOpen` says whether a
 *  dialog is up. */
function menuPage({ open = true, rows, activeElement, inSubmenu = false, dialogOpen = () => false } = {}) {
  const items = rows ?? [row('New Session'), row('Load Session'), row('Open Recent', { submenu: true }), row('Save Session')];
  const doc = { activeElement: activeElement === undefined ? items[0] : activeElement };
  const win = new EventTarget();
  let isOpen = open;
  let sub = inSubmenu;
  const menu = {
    rows: () => (isOpen ? items : null),
    labelOf: (r) => r.label,
    close: vi.fn(() => { isOpen = false; }),
    closeForDialog: vi.fn(() => { isOpen = false; }),
    openSubmenu: vi.fn((r) => !!r?.submenu),
    leaveSubmenu: vi.fn(() => {
      const was = sub;
      sub = false;
      return was;
    }),
    switchMenu: vi.fn(),
    keysUsed: vi.fn(),
  };
  startOpenMenuKeys({ win, doc, menu, dialogOpen });
  const list = vi.fn();
  win.addEventListener('keydown', list);
  return { win, doc, items, menu, list };
}

describe('an open menu owns the arrows, Enter and Esc (#2060)', () => {
  it('ArrowDown moves to the next item and reaches no list behind the menu', () => {
    const { win, items, list, menu } = menuPage();
    const event = key('keydown', { key: 'ArrowDown' });
    win.dispatchEvent(event);
    expect(items[1].focus).toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
    expect(menu.keysUsed).toHaveBeenCalled();
  });

  it('the arrows step over a greyed item', () => {
    const items = [row('New Session'), row('Load Session', { disabled: true }), row('Save Session')];
    const { win } = menuPage({ rows: items });
    win.dispatchEvent(key('keydown', { key: 'ArrowDown' }));
    expect(items[1].focus).not.toHaveBeenCalled();
    expect(items[2].focus).toHaveBeenCalled();
  });

  it('Enter reaches no list behind the menu, and keeps its default so the focused item clicks', () => {
    const { win, list } = menuPage();
    const event = key('keydown', { key: 'Enter' });
    win.dispatchEvent(event);
    expect(list).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
  });

  it('Enter with the focus on none of the open level\'s items clicks nothing, the focused element included', () => {
    // An empty Open Recent: its own row has the focus, and its rows are all greyed.
    const items = [row('No recent sessions', { disabled: true }), row('Clear Recent', { disabled: true })];
    const { win, list } = menuPage({ rows: items, activeElement: { submenuRow: true }, inSubmenu: true });
    const event = key('keydown', { key: 'Enter' });
    win.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    items.forEach((r) => expect(r.click).not.toHaveBeenCalled());
    expect(list).not.toHaveBeenCalled();
  });

  it("Enter on a menu's own button keeps its default, so it closes that menu or switches to it, as Space does", () => {
    const { win, list } = menuPage({ activeElement: menuThing('button') });
    const event = key('keydown', { key: 'Enter' });
    win.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
    expect(list).not.toHaveBeenCalled();
  });

  it('Space with the focus on a control outside the menu presses nothing and reaches no list', () => {
    const { win, list, menu } = menuPage({ activeElement: { tagName: 'BUTTON', closest: () => null } });
    const event = key('keydown', { key: ' ' });
    win.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
    expect(menu.close).not.toHaveBeenCalled();
  });

  it("Alt + Space keeps its default, so Windows opens the window's own menu", () => {
    const { win } = menuPage({ activeElement: { tagName: 'BUTTON', closest: () => null } });
    const event = key('keydown', { key: ' ', altKey: true });
    win.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
  });

  it("Space on a menu's own button or item keeps its default, so it presses that", () => {
    for (const where of ['button', 'item']) {
      const { win } = menuPage({ activeElement: menuThing(where) });
      const event = key('keydown', { key: ' ' });
      win.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
    }
  });

  it("a space typed into a text field stays the field's", () => {
    const { win, list } = menuPage({ activeElement: { tagName: 'INPUT', type: 'text', closest: () => null } });
    const event = key('keydown', { key: ' ' });
    win.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
    expect(list).toHaveBeenCalled();
  });

  it('Esc closes the menu and reaches nothing else', () => {
    const { win, menu, list } = menuPage();
    win.dispatchEvent(key('keydown', { key: 'Escape' }));
    expect(menu.close).toHaveBeenCalled();
    expect(list).not.toHaveBeenCalled();
    expect(menu.keysUsed).not.toHaveBeenCalled();
  });

  it('a dialog over a menu left open closes the menu at the first key, which goes on to the dialog', () => {
    const { win, items, menu, list } = menuPage({ dialogOpen: () => true });
    for (const k of ['n', 'Enter', 'ArrowDown']) {
      const event = key('keydown', { key: k });
      win.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
    }
    items.forEach((r) => expect(r.click).not.toHaveBeenCalled());
    expect(items[1].focus).not.toHaveBeenCalled();
    expect(menu.closeForDialog).toHaveBeenCalledTimes(1);
    expect(menu.close).not.toHaveBeenCalled();
    expect(list).toHaveBeenCalledTimes(3);
  });

  it("a dialog's first key lets go of a menu item's or button's focus and puts it nowhere, so Enter clicks nothing", () => {
    // The mouse opened File (its button has the focus), or Alt + F did (New Session has it).
    for (const where of ['button', 'item']) {
      const active = { ...menuThing(where), blur: vi.fn() };
      const { win, items, menu, doc } = menuPage({ activeElement: active, dialogOpen: () => true });
      const event = key('keydown', { key: 'Enter' });
      win.dispatchEvent(event);
      expect(menu.closeForDialog).toHaveBeenCalledTimes(1);
      expect(menu.close).not.toHaveBeenCalled();
      expect(active.blur).toHaveBeenCalledTimes(1);
      items.forEach((r) => expect(r.focus).not.toHaveBeenCalled());
      expect(doc.activeElement).toBe(active);
      expect(event.defaultPrevented).toBe(false);
    }
  });

  it('a dialog that comes up over an open menu gets the key, Esc and Space too, and the menu closes', () => {
    for (const k of ['ArrowDown', 'Enter', 'Escape', ' ']) {
      const { win, items, menu, list } = menuPage({ dialogOpen: () => true });
      const event = key('keydown', { key: k });
      win.dispatchEvent(event);
      expect(menu.closeForDialog).toHaveBeenCalled();
      expect(menu.close).not.toHaveBeenCalled();
      expect(menu.leaveSubmenu).not.toHaveBeenCalled();
      expect(items[1].focus).not.toHaveBeenCalled();
      expect(event.defaultPrevented).toBe(false);
      expect(list).toHaveBeenCalledTimes(1);
    }
  });

  it("a dialog's first key leaves a focus outside the menus alone", () => {
    const active = { closest: () => null, blur: vi.fn() };
    const { win, menu } = menuPage({ activeElement: active, dialogOpen: () => true });
    win.dispatchEvent(key('keydown', { key: 'Enter' }));
    expect(menu.closeForDialog).toHaveBeenCalled();
    expect(active.blur).not.toHaveBeenCalled();
  });

  it('with no menu open the keys, letters included, go on to the page', () => {
    const { win, menu, list } = menuPage({ open: false });
    for (const k of ['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Enter', 'Escape', ' ', 'n']) {
      win.dispatchEvent(key('keydown', { key: k }));
    }
    expect(list).toHaveBeenCalledTimes(8);
    expect(menu.close).not.toHaveBeenCalled();
  });
});

describe("an open menu's item letters (#2060)", () => {
  it("a letter runs the item it starts, and reaches no list behind the menu", () => {
    const { win, items, list, menu } = menuPage();
    const event = key('keydown', { key: 'l' });
    win.dispatchEvent(event);
    expect(items[1].click).toHaveBeenCalledTimes(1);
    expect(items[0].click).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
    expect(menu.keysUsed).toHaveBeenCalled();
  });

  it('either case picks it, and so does the letter with Alt still held from Alt + F', () => {
    const { win, items } = menuPage();
    win.dispatchEvent(key('keydown', { key: 'N', shiftKey: true }));
    win.dispatchEvent(key('keydown', { key: 'n', altKey: true }));
    expect(items[0].click).toHaveBeenCalledTimes(2);
  });

  it("a greyed item's letter does nothing", () => {
    const items = [row('New Session'), row('Load Session', { disabled: true })];
    const { win } = menuPage({ rows: items });
    win.dispatchEvent(key('keydown', { key: 'l' }));
    expect(items[1].click).not.toHaveBeenCalled();
  });

  it("a submenu's letter opens it rather than clicking its row", () => {
    const { win, items, menu } = menuPage();
    win.dispatchEvent(key('keydown', { key: 'o' }));
    expect(menu.openSubmenu).toHaveBeenCalledWith(items[2]);
    expect(items[2].click).not.toHaveBeenCalled();
  });

  it('a letter no item starts does nothing, and still reaches no list behind the menu', () => {
    const { win, items, list } = menuPage();
    win.dispatchEvent(key('keydown', { key: 'x' }));
    items.forEach((r) => expect(r.click).not.toHaveBeenCalled());
    expect(list).not.toHaveBeenCalled();
  });

  it('a digit picks a numbered row, as in Open Recent', () => {
    const items = [row('1'), row('2'), row('Clear Recent')];
    const { win } = menuPage({ rows: items, inSubmenu: true });
    win.dispatchEvent(key('keydown', { key: '2' }));
    expect(items[1].click).toHaveBeenCalled();
  });

  it('Alt + H is left to the menu bar, which switches to Help', () => {
    const items = [row('Help me'), row('New Session')];
    const { win, list } = menuPage({ rows: items });
    win.dispatchEvent(key('keydown', { key: 'h', altKey: true }));
    expect(items[0].click).not.toHaveBeenCalled();
    expect(list).toHaveBeenCalled();
  });

  it('Ctrl + a letter is a shortcut, not an item letter', () => {
    const { win, items, list } = menuPage();
    win.dispatchEvent(key('keydown', { key: 'n', ctrlKey: true }));
    expect(items[0].click).not.toHaveBeenCalled();
    expect(list).toHaveBeenCalled();
  });

  it('a letter typed into a text field stays the field\'s', () => {
    const { win, items, list } = menuPage({ activeElement: { tagName: 'INPUT', type: 'text' } });
    const event = key('keydown', { key: 'n' });
    win.dispatchEvent(event);
    expect(items[0].click).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
    expect(list).toHaveBeenCalled();
  });
});

describe("a submenu's keys (#2060)", () => {
  it('Right or Enter on the submenu row opens it; Enter on it clicks nothing', () => {
    const items = [row('New Session'), row('Open Recent', { submenu: true })];
    const { win, menu } = menuPage({ rows: items, activeElement: items[1] });
    win.dispatchEvent(key('keydown', { key: 'ArrowRight' }));
    const enter = key('keydown', { key: 'Enter' });
    win.dispatchEvent(enter);
    expect(menu.openSubmenu).toHaveBeenCalledTimes(2);
    expect(enter.defaultPrevented).toBe(true);
  });

  it('Right on the submenu row opens the submenu and switches no menu', () => {
    const items = [row('New Session'), row('Open Recent', { submenu: true })];
    const { win, menu } = menuPage({ rows: items, activeElement: items[1] });
    win.dispatchEvent(key('keydown', { key: 'ArrowRight' }));
    expect(menu.openSubmenu).toHaveBeenCalledWith(items[1]);
    expect(menu.switchMenu).not.toHaveBeenCalled();
  });

  it('Right inside the submenu, on an item with no submenu of its own, opens the next menu', () => {
    const items = [row('1 match.dodstudio'), row('Clear Recent')];
    const { win, menu, list } = menuPage({ rows: items, inSubmenu: true });
    const event = key('keydown', { key: 'ArrowRight' });
    win.dispatchEvent(event);
    expect(menu.switchMenu).toHaveBeenCalledWith(1);
    expect(menu.leaveSubmenu).not.toHaveBeenCalled();
    expect(items[0].click).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
  });

  it('Esc in an open submenu goes back to its row and leaves the menu open', () => {
    const { win, menu } = menuPage({ inSubmenu: true });
    win.dispatchEvent(key('keydown', { key: 'Escape' }));
    expect(menu.leaveSubmenu).toHaveBeenCalled();
    expect(menu.close).not.toHaveBeenCalled();
    win.dispatchEvent(key('keydown', { key: 'Escape' }));
    expect(menu.close).toHaveBeenCalled();
  });

  it('Left in an open submenu goes back to its row and switches no menu', () => {
    const { win, menu } = menuPage({ inSubmenu: true });
    const event = key('keydown', { key: 'ArrowLeft' });
    win.dispatchEvent(event);
    expect(menu.leaveSubmenu).toHaveBeenCalled();
    expect(menu.switchMenu).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
  });
});

describe("Left and Right at a menu's top level switch menus, as in Windows (#2060)", () => {
  it('Right on an item with no submenu opens the next menu and reaches no list behind the menu', () => {
    const { win, menu, items, list } = menuPage();
    const event = key('keydown', { key: 'ArrowRight' });
    win.dispatchEvent(event);
    expect(menu.switchMenu).toHaveBeenCalledWith(1);
    expect(items[0].click).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
  });

  it('Left at the top level, with no submenu to leave, opens the menu before', () => {
    const { win, menu, list } = menuPage();
    const event = key('keydown', { key: 'ArrowLeft' });
    win.dispatchEvent(event);
    expect(menu.leaveSubmenu).toHaveBeenCalled();
    expect(menu.switchMenu).toHaveBeenCalledWith(-1);
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
  });

  it("with the focus on the menu's own button (opened with the mouse) Left and Right still switch", () => {
    const { win, menu } = menuPage({ activeElement: menuThing('button') });
    win.dispatchEvent(key('keydown', { key: 'ArrowRight' }));
    win.dispatchEvent(key('keydown', { key: 'ArrowLeft' }));
    expect(menu.openSubmenu).not.toHaveBeenCalled();
    expect(menu.switchMenu.mock.calls).toEqual([[1], [-1]]);
  });
});

describe('focusAfterPick (#2060)', () => {
  it('an item picked from a menu the keys opened hands the focus back', () => {
    const item = {};
    const back = { focus: vi.fn() };
    focusAfterPick({ doc: { activeElement: item }, panel: { contains: (el) => el === item }, back });
    expect(back.focus).toHaveBeenCalled();
  });

  it('an item whose place before the menu takes no focus lets go of it, not left on the hidden item', () => {
    const item = { blur: vi.fn() };
    const doc = { activeElement: item };
    const back = { focus: vi.fn() };
    focusAfterPick({ doc, panel: { contains: (el) => el === item }, back });
    expect(back.focus).toHaveBeenCalled();
    expect(item.blur).toHaveBeenCalled();
  });

  it('an item that moved the focus itself keeps it where it is', () => {
    const back = { focus: vi.fn() };
    focusAfterPick({ doc: { activeElement: { dialog: true } }, panel: { contains: () => false }, back });
    expect(back.focus).not.toHaveBeenCalled();
  });

  it('a menu the mouse opened leaves no focus on its hidden item', () => {
    const item = { blur: vi.fn() };
    focusAfterPick({ doc: { activeElement: item }, panel: { contains: (el) => el === item }, back: null });
    expect(item.blur).toHaveBeenCalled();
  });
});

describe('letGoOfMenuButton (#2301)', () => {
  /** File's or Help's own button holding the focus, as `classList` finds it. */
  const menuButton = () => ({ ...menuThing('button'), blur: vi.fn() });

  it('Esc on a menu the mouse opened takes the focus off its button, so no focus ring is left on File', () => {
    const button = menuButton();
    letGoOfMenuButton({ doc: { activeElement: button }, openedByMouse: true });
    expect(button.blur).toHaveBeenCalled();
  });

  it('a button reached with Tab, its menu opened with Enter or Space, keeps the focus and its ring', () => {
    const button = menuButton();
    letGoOfMenuButton({ doc: { activeElement: button }, openedByMouse: false });
    expect(button.blur).not.toHaveBeenCalled();
  });

  it('a focus on a page control, not a menu button, is left where it is', () => {
    const control = { ...menuThing('item'), closest: () => null, blur: vi.fn() };
    letGoOfMenuButton({ doc: { activeElement: control }, openedByMouse: true });
    expect(control.blur).not.toHaveBeenCalled();
  });
});

describe('setMenuItemLabel (#2060)', () => {
  it("writes into the item's label span, which keeps its letter, not over the item", () => {
    const label = { textContent: 'Check for Updates' };
    const item = { id: 'update-check-btn', textContent: 'untouched', querySelector: vi.fn(() => label) };
    setMenuItemLabel(item, 'Update Available');
    expect(item.querySelector).toHaveBeenCalledWith(':scope > .menu-label');
    expect(label.textContent).toBe('Update Available');
    expect(item.textContent).toBe('untouched');
  });

  it('an item with no label span throws, rather than losing its key unseen', () => {
    const item = { id: 'update-check-btn', querySelector: () => null };
    expect(() => setMenuItemLabel(item, 'Update Available')).toThrow(/update-check-btn/);
  });
});

describe('isInOpenMenu', () => {
  const line = { closest: () => null };
  const elsewhere = { closest: () => null };
  const panel = { contains: (el) => el === line };
  it('is so for a line of the open menu, and for a right-click menu over it', () => {
    expect(isInOpenMenu(line, panel)).toBe(true);
    expect(isInOpenMenu({ closest: (sel) => (sel === '.context-menu' ? {} : null) }, panel)).toBe(true);
  });
  it('is not so elsewhere, or with no menu open', () => {
    expect(isInOpenMenu(elsewhere, panel)).toBe(false);
    expect(isInOpenMenu(line, null)).toBe(false);
  });
});
