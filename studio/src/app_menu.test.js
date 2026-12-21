import { describe, it, expect, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { altMenuFor, isTextEntry, menuItemAfter, startAltMenuKeys } from './app_menu.js';
import { STRINGS } from './strings.js';

/** A key event as the page gets it: Node has Event but no KeyboardEvent. */
function key(type, init) {
  return Object.assign(new Event(type, { cancelable: true }), { altKey: false, ctrlKey: false, metaKey: false, ...init });
}

/** A window and document that take listeners, and a body whose classes can
 *  be read back. */
function page(activeElement = null) {
  const classes = new Set();
  const doc = new EventTarget();
  doc.activeElement = activeElement;
  doc.body = { classList: { toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)) } };
  const win = new EventTarget();
  const openMenu = vi.fn();
  startAltMenuKeys({ win, doc, openMenu });
  return { win, doc, openMenu, held: () => classes.has('alt-held') };
}

describe('Alt + a letter opens a menu (#2060)', () => {
  it('Alt + F opens File and Alt + H opens Help, either case', () => {
    expect(altMenuFor({ altKey: true, key: 'f' })).toBe('file');
    expect(altMenuFor({ altKey: true, key: 'F', shiftKey: true })).toBe('file');
    expect(altMenuFor({ altKey: true, key: 'h' })).toBe('help');
  });

  it('a letter without Alt, another letter, or Ctrl + Alt (AltGr) opens nothing', () => {
    expect(altMenuFor({ altKey: false, key: 'f' })).toBeNull();
    expect(altMenuFor({ altKey: true, key: 'x' })).toBeNull();
    expect(altMenuFor({ altKey: true, ctrlKey: true, key: 'f' })).toBeNull();
    expect(altMenuFor({ altKey: true, metaKey: true, key: 'h' })).toBeNull();
    expect(altMenuFor({ altKey: true })).toBeNull();
  });

  it('each menu in the page opens by the first letter of its label, no letter twice', () => {
    const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
    const menus = [...html.matchAll(/data-menu="(\w+)">\s*<button[^>]*><span class="menu-label" data-str="NAV\.(\w+)">/g)];
    expect(menus.map(([, menu]) => menu)).toEqual(['file', 'help']);
    const letters = menus.map(([, menu, label]) => {
      const letter = STRINGS.NAV[label][0].toLowerCase();
      expect(altMenuFor({ altKey: true, key: letter })).toBe(menu);
      return letter;
    });
    expect(new Set(letters).size).toBe(letters.length);
  });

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

describe('isTextEntry (#2060)', () => {
  it('text inputs, text areas and editable elements take typing', () => {
    expect(isTextEntry({ tagName: 'INPUT', type: 'text' })).toBe(true);
    expect(isTextEntry({ tagName: 'INPUT', type: 'number' })).toBe(true);
    expect(isTextEntry({ tagName: 'INPUT' })).toBe(true);
    expect(isTextEntry({ tagName: 'TEXTAREA' })).toBe(true);
    expect(isTextEntry({ tagName: 'DIV', isContentEditable: true })).toBe(true);
  });

  it('a checkbox, a button or no focus at all does not', () => {
    expect(isTextEntry({ tagName: 'INPUT', type: 'checkbox' })).toBe(false);
    expect(isTextEntry({ tagName: 'BUTTON' })).toBe(false);
    expect(isTextEntry(null)).toBe(false);
  });
});

describe('menuItemAfter (#2060)', () => {
  const items = ['new', 'load', 'save'];

  it('the arrows step through the items and wrap at both ends', () => {
    expect(menuItemAfter(items, 'new', 1)).toBe('load');
    expect(menuItemAfter(items, 'save', 1)).toBe('new');
    expect(menuItemAfter(items, 'new', -1)).toBe('save');
  });

  it('with no item focused, down starts at the first and up at the last', () => {
    expect(menuItemAfter(items, null, 1)).toBe('new');
    expect(menuItemAfter(items, null, -1)).toBe('save');
    expect(menuItemAfter([], null, 1)).toBeNull();
  });
});
