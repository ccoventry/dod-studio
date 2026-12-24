import { describe, it, expect, vi } from 'vitest';
import { focusAfterPick, startAltMenuKeys, startOpenMenuKeys } from './app_menu.js';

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

/** A window with a menu's keys started on it and a list's own key handler
 *  after them, as master_pane.js and analyzer_browser.js add theirs. */
function menuPage({ open = true, dialog = false } = {}) {
  const items = [{ focus: vi.fn() }, { focus: vi.fn() }];
  const doc = { activeElement: items[0] };
  const win = new EventTarget();
  let isOpen = open;
  const escape = vi.fn(() => { isOpen = false; });
  const dismiss = vi.fn(() => { isOpen = false; });
  startOpenMenuKeys({ win, doc, openItems: () => (isOpen ? items : null), escape, dismiss, dialogOpen: () => dialog });
  const list = vi.fn();
  win.addEventListener('keydown', list);
  return { win, items, escape, dismiss, list };
}

describe('an open menu owns the arrows, Enter and Esc (#2060)', () => {
  it('ArrowDown moves to the next item and reaches no list behind the menu', () => {
    const { win, items, list } = menuPage();
    const event = key('keydown', { key: 'ArrowDown' });
    win.dispatchEvent(event);
    expect(items[1].focus).toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
    expect(list).not.toHaveBeenCalled();
  });

  it('Enter reaches no list behind the menu, and keeps its default so the focused item clicks', () => {
    const { win, list } = menuPage();
    const event = key('keydown', { key: 'Enter' });
    win.dispatchEvent(event);
    expect(list).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
  });

  it('Esc closes the menu and reaches nothing else', () => {
    const { win, escape, list } = menuPage();
    win.dispatchEvent(key('keydown', { key: 'Escape' }));
    expect(escape).toHaveBeenCalled();
    expect(list).not.toHaveBeenCalled();
  });

  it('Left and Right move nothing in the menu and reach no list behind it', () => {
    const { win, items, list } = menuPage();
    for (const k of ['ArrowLeft', 'ArrowRight']) win.dispatchEvent(key('keydown', { key: k }));
    for (const item of items) expect(item.focus).not.toHaveBeenCalled();
    expect(list).not.toHaveBeenCalled();
  });

  it('a dialog that comes up over an open menu gets the key, and the menu closes', () => {
    for (const k of ['ArrowDown', 'Enter', 'Escape', ' ']) {
      const { win, items, escape, dismiss, list } = menuPage({ dialog: true });
      const event = key('keydown', { key: k });
      win.dispatchEvent(event);
      expect(dismiss).toHaveBeenCalled();
      expect(escape).not.toHaveBeenCalled();
      expect(items[1].focus).not.toHaveBeenCalled();
      expect(event.defaultPrevented).toBe(false);
      expect(list).toHaveBeenCalledTimes(1);
    }
  });

  it('with no menu open the keys go on to the page', () => {
    const { win, escape, list } = menuPage({ open: false });
    for (const k of ['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Enter', 'Escape']) win.dispatchEvent(key('keydown', { key: k }));
    expect(list).toHaveBeenCalledTimes(6);
    expect(escape).not.toHaveBeenCalled();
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
