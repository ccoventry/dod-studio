import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { accessKeyOf, altMenuFor, isTextEntry, menuItemAfter, menuLetterFor, recentRowKey, rowForLetter } from './app_menu_logic.js';
import { RECENT_PROJECTS_CAP } from './recent_projects.js';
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

  it('Left and Right along the menu bar wrap round: Right on Help is File, Left on File is Help', () => {
    const bar = ['file', 'help'];
    expect(menuItemAfter(bar, 'file', 1)).toBe('help');
    expect(menuItemAfter(bar, 'help', -1)).toBe('file');
    expect(menuItemAfter(bar, 'help', 1)).toBe('file');
    expect(menuItemAfter(bar, 'file', -1)).toBe('help');
  });
});

describe('accessKeyOf (#2060)', () => {
  it("an item's letter is its label's first character, lower-cased", () => {
    expect(accessKeyOf('New Session')).toBe('n');
    expect(accessKeyOf("What's New")).toBe('w');
    expect(accessKeyOf('3')).toBe('3');
    expect(accessKeyOf('')).toBeNull();
    expect(accessKeyOf(undefined)).toBeNull();
  });
});

describe('menuLetterFor (#2060)', () => {
  it('a letter or digit, either case, with or without Alt', () => {
    expect(menuLetterFor({ key: 'n' })).toBe('n');
    expect(menuLetterFor({ key: 'N', shiftKey: true })).toBe('n');
    expect(menuLetterFor({ key: 'l', altKey: true })).toBe('l');
    expect(menuLetterFor({ key: '0' })).toBe('0');
  });

  it('Alt + F and Alt + H, Ctrl or Meta shortcuts, Space and named keys are no item letter', () => {
    expect(menuLetterFor({ key: 'f', altKey: true })).toBeNull();
    expect(menuLetterFor({ key: 'h', altKey: true })).toBeNull();
    expect(menuLetterFor({ key: 'n', ctrlKey: true })).toBeNull();
    expect(menuLetterFor({ key: 'n', metaKey: true })).toBeNull();
    expect(menuLetterFor({ key: ' ' })).toBeNull();
    expect(menuLetterFor({ key: 'Enter' })).toBeNull();
    expect(menuLetterFor({ key: 'Alt', altKey: true })).toBeNull();
    expect(menuLetterFor({})).toBeNull();
  });

  it('a plain F or H in an open menu is an item letter, not a menu switch', () => {
    expect(menuLetterFor({ key: 'f' })).toBe('f');
    expect(menuLetterFor({ key: 'h' })).toBe('h');
  });
});

describe('rowForLetter (#2060)', () => {
  const rows = [{ label: 'New Session' }, { label: 'Load Session' }];
  const labelOf = (r) => r.label;

  it('finds the row the letter starts, and none for a letter no row starts', () => {
    expect(rowForLetter(rows, 'l', labelOf)).toBe(rows[1]);
    expect(rowForLetter(rows, 'x', labelOf)).toBeNull();
    expect(rowForLetter([], 'n', labelOf)).toBeNull();
  });
});

describe('recentRowKey (#2060)', () => {
  it('numbers the rows 1 to 9, then 0 for the tenth, as Windows numbers recent files', () => {
    expect(recentRowKey(0)).toBe('1');
    expect(recentRowKey(8)).toBe('9');
    expect(recentRowKey(9)).toBe('0');
    expect(recentRowKey(10)).toBeNull();
    expect(recentRowKey(-1)).toBeNull();
  });

  it('every row Open Recent keeps gets a digit of its own', () => {
    const keys = Array.from({ length: RECENT_PROJECTS_CAP }, (_, i) => recentRowKey(i));
    expect(keys).not.toContain(null);
    expect(new Set(keys).size).toBe(RECENT_PROJECTS_CAP);
  });
});

describe('no menu has two items with the same letter (#2060)', () => {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  const resolve = (key) => key.split('.').reduce((obj, part) => obj?.[part], STRINGS);

  /** The STRINGS keys of each item label in one menu of index.html, in
   *  order. Open Recent's own rows are built by recent_projects.js and
   *  checked below. */
  function itemLabels(menu) {
    const start = html.indexOf(`data-menu="${menu}"`);
    const next = html.indexOf('data-menu="', start + 1);
    const section = html.slice(start, next < 0 ? undefined : next);
    const items = [...section.matchAll(/class="menu-dropdown-item[^"]*"/g)];
    const labels = [...section.matchAll(/class="menu-dropdown-item[^"]*"[^>]*>\s*<span class="menu-label"[^>]*data-str="([\w.]+)"/g)];
    // Every item is matched: one added without its label span first would
    // get no letter and no underline, and be skipped here.
    expect(labels.length).toBe(items.length);
    return labels.map(([, key]) => key);
  }

  /** Fails naming the clash when two labels start with the same letter. */
  function expectNoClash(labels) {
    const seen = new Map();
    labels.forEach((label) => {
      const letter = accessKeyOf(label);
      expect(letter, `"${label}" has no letter`).not.toBeNull();
      expect(seen.get(letter), `"${label}" and "${seen.get(letter)}" share the letter ${letter}`).toBeUndefined();
      seen.set(letter, label);
    });
  }

  it('File: each item starts with a letter of its own', () => {
    const keys = itemLabels('file');
    expect(keys).toEqual([
      'NAV.NEW_SESSION_BUTTON', 'NAV.LOAD_SESSION_BUTTON', 'NAV.OPEN_RECENT', 'NAV.SAVE_SESSION_BUTTON', 'NAV.RESCAN_RECENT',
    ]);
    expectNoClash(keys.map(resolve));
  });

  it('Help: each item starts with a letter of its own, with Check for Updates read either way it is labelled', () => {
    const keys = itemLabels('help');
    expect(keys).toContain('FOOTER.CHECK_UPDATES_BUTTON');
    const labels = keys.map(resolve);
    expectNoClash(labels);
    // updater_pane.js relabels Check for Updates once an update is out.
    expectNoClash(labels.map((label) => (label === STRINGS.FOOTER.CHECK_UPDATES_BUTTON ? STRINGS.FOOTER.UPDATE_AVAILABLE_BUTTON : label)));
  });

  it("Open Recent: the rows' digits, the empty list's line and Clear Recent each have their own", () => {
    const digits = Array.from({ length: RECENT_PROJECTS_CAP }, (_, i) => recentRowKey(i));
    expectNoClash([...digits, STRINGS.NAV.CLEAR_RECENT]);
    expectNoClash([STRINGS.NAV.OPEN_RECENT_EMPTY, STRINGS.NAV.CLEAR_RECENT]);
  });
});
