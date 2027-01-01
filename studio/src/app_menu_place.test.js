import { describe, it, expect, vi, afterEach } from 'vitest';
import { initAppMenu, placeBeforeKeys } from './app_menu.js';

/** An element, as placeBeforeKeys looks at it: in a menu or not, a menu's own button or not. */
const thing = ({ inMenu, isButton = false }) => ({
  closest: (sel) => (inMenu && sel === '.menu-dropdown' ? {} : null),
  classList: { contains: (name) => isButton && name === 'menu-dropdown-btn' },
});

describe('where the focus goes back to after the keys worked a menu (part of #2273)', () => {
  const page = {};
  const place = (active, openedByMouse) => placeBeforeKeys({ active, openedByMouse, page });

  it("is Help's own button when it was reached with Tab, not when the mouse pressed it", () => {
    const help = thing({ inMenu: true, isButton: true });
    expect(place(help, false)).toBe(help);
    expect(place(help, true)).toBe(page);
  });

  it('is a control of the page, and no item of a menu', () => {
    const control = thing({ inMenu: false });
    expect(place(control, true)).toBe(control);
    expect(place(thing({ inMenu: true }), false)).toBe(page);
    expect(place(null, false)).toBe(page);
  });
});

describe('an item of a menu opened with Enter or Space, then reached with Tab (part of #2273)', () => {
  afterEach(() => vi.unstubAllGlobals());

  /** What has the focus once the item is picked, its menu opened by a click of `detail`. */
  function focusAfterPicking(detail) {
    const heard = {};
    const node = (name) => ({
      addEventListener: (type, run) => { heard[`${name} ${type}`] ??= run; },
      focus() { document.activeElement = this; },
    });
    const button = node('button');
    const item = { blur() { document.activeElement = document.body; } };
    const panel = Object.assign(node('panel'), { contains: (el) => el === item, querySelectorAll: () => [] });
    const menu = {
      dataset: { menu: 'help' },
      classList: { contains: () => false, add() {}, remove() {} },
      querySelector: (sel) => (sel === '.menu-dropdown-btn' ? button : panel),
      querySelectorAll: () => [],
      dispatchEvent() {},
    };
    vi.stubGlobal('window', { addEventListener() {} });
    vi.stubGlobal('document', {
      body: node('body'), addEventListener() {}, querySelectorAll: () => [menu], querySelector: () => null,
    });
    initAppMenu();
    heard['button click']({ detail, stopPropagation() {} });
    document.activeElement = item;
    heard['panel click']();
    if (document.activeElement === button) return 'button';
    return document.activeElement === document.body ? 'page' : 'item';
  }

  it("gives the focus back to the menu's button, as no arrow was needed", () => {
    expect(focusAfterPicking(0)).toBe('button');
  });

  it('gives it to no button when the mouse opened the menu', () => {
    expect(focusAfterPicking(1)).toBe('page');
  });
});
