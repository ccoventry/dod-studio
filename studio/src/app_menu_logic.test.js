import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { altMenuFor, isTextEntry, menuItemAfter } from './app_menu_logic.js';
import { STRINGS } from './strings.js';

describe('altMenuFor (#2060)', () => {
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
    // Every menu in the page is matched: one added without the label span
    // would otherwise be skipped here and get no key and no underline.
    const allMenus = [...html.matchAll(/data-menu="(\w+)"/g)];
    expect(menus.length).toBe(allMenus.length);
    expect(menus.map(([, menu]) => menu)).toEqual(['file', 'help']);
    const letters = menus.map(([, menu, label]) => {
      const letter = STRINGS.NAV[label][0].toLowerCase();
      expect(altMenuFor({ altKey: true, key: letter })).toBe(menu);
      return letter;
    });
    expect(new Set(letters).size).toBe(letters.length);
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
