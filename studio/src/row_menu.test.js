// A list's right-click menus (row_menu.js, #1111): which row is meant, and which
// of the events a menu key raises opens it.
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

let opened;
vi.mock('./context_menu.js', () => ({ createContextMenu: () => ({ open: (spec) => { opened.push(spec); } }) }));
const { startRowMenu } = await import('./row_menu.js');

/** An element `closest(selector)` can walk: `rows` are the selectors it answers to. */
function node({ tagName = 'SPAN', type, parent = null, isRow = false }) {
  const classes = new Set();
  const el = {
    tagName, type, parent, isRow, classes,
    classList: { add: (c) => classes.add(c), remove: (c) => classes.delete(c) },
    getBoundingClientRect: () => ({ left: 10, bottom: 20 }),
    closest() {
      let at = el;
      while (at && !at.isRow) at = at.parent;
      return at;
    },
  };
  return el;
}

let now;
let fire;
const menuOf = vi.fn(() => ({ label: 'x', items: [] }));
beforeEach(() => {
  opened = [];
  now = 1000;
  menuOf.mockClear();
  vi.spyOn(performance, 'now').mockImplementation(() => now);
  const on = {};
  startRowMenu({ addEventListener: (type, fn) => { on[type] = fn; } }, '.row', menuOf);
  fire = (type, target, more = {}) => {
    const e = { target, clientX: 5, clientY: 6, preventDefault: vi.fn(), ...more };
    on[type](e);
    return e;
  };
});
afterEach(() => vi.restoreAllMocks());

describe('a list\'s right-click menus', () => {
  it('means the inner of two rows, and outlines it while the menu is open', () => {
    const outer = node({ isRow: true });
    const inner = node({ isRow: true, parent: outer });
    fire('contextmenu', node({ parent: inner }));
    expect(menuOf).toHaveBeenCalledWith(inner);
    expect(opened[0]).toMatchObject({ at: { x: 5, y: 6 }, focusFirst: false });
    expect(inner.classes.has('context-target')).toBe(true);
    opened[0].onClose();
    expect(inner.classes.has('context-target')).toBe(false);
  });

  it('leaves a text box in a row to the text, and a tick box to the row', () => {
    const row = node({ isRow: true });
    const e = fire('contextmenu', node({ tagName: 'INPUT', type: 'text', parent: row }));
    expect(opened).toEqual([]);
    expect(e.preventDefault).not.toHaveBeenCalled();
    fire('contextmenu', node({ tagName: 'INPUT', type: 'checkbox', parent: row }));
    expect(opened).toHaveLength(1);
  });

  it('opens once for a menu key, whose own contextmenu event follows', () => {
    const inside = node({ parent: node({ isRow: true }) });
    fire('keydown', inside, { key: 'F10', shiftKey: true });
    expect(opened[0]).toMatchObject({ at: { x: 10, y: 24 }, focusFirst: true });
    now += 100;
    expect(fire('contextmenu', inside).preventDefault).toHaveBeenCalled();
    expect(opened).toHaveLength(1);
    now += 1000;
    fire('contextmenu', inside);
    expect(opened).toHaveLength(2);
  });
});
