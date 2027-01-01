import { describe, it, expect, vi } from 'vitest';
import { SAME_KEY_PRESS_MS, clampToViewport, normalizeItems, itemState, nextIndex, onMenuAsked } from './context_menu.js';

const view = { width: 800, height: 600 };
const size = { width: 200, height: 300 };

describe('clampToViewport', () => {
  it('leaves a menu that fits where it was asked for', () => {
    expect(clampToViewport({ x: 100, y: 100 }, size, view)).toEqual({ x: 100, y: 100 });
  });
  it('slides back from the right and bottom edges', () => {
    expect(clampToViewport({ x: 790, y: 590 }, size, view)).toEqual({ x: 596, y: 296 });
  });
  it('never goes past the top or left margin', () => {
    expect(clampToViewport({ x: -5, y: -5 }, size, view)).toEqual({ x: 4, y: 4 });
  });
  it('a menu taller than the window starts at the top margin', () => {
    expect(clampToViewport({ x: 10, y: 300 }, { width: 100, height: 900 }, view).y).toBe(4);
  });
});

describe('normalizeItems', () => {
  const sep = { separator: true };
  const a = { label: 'A' };
  const b = { label: 'B' };
  it('drops falsy slots and stray separators', () => {
    expect(normalizeItems([sep, a, sep, sep, null, false, sep, b, sep])).toEqual([a, sep, b]);
  });
  it('is empty when nothing is left', () => {
    expect(normalizeItems([sep, null])).toEqual([]);
  });
});

describe('itemState', () => {
  it('an enabled item shows its own title', () => {
    expect(itemState({ title: 'hi' })).toEqual({ enabled: true, tooltip: 'hi' });
  });
  it('a dimmed item shows the reason', () => {
    expect(itemState({ disabled: 'no demo', title: 'hi' })).toEqual({ enabled: false, tooltip: 'no demo' });
  });
  it('disabled: true dims without a reason', () => {
    expect(itemState({ disabled: true })).toEqual({ enabled: false, tooltip: '' });
  });
});

describe('nextIndex', () => {
  const items = [{ label: 'a' }, { separator: true }, { label: 'b', disabled: 'x' }, { label: 'c' }];
  it('skips separators and dimmed items', () => {
    expect(nextIndex(items, 0, 1)).toBe(3);
  });
  it('wraps around both ways', () => {
    expect(nextIndex(items, 3, 1)).toBe(0);
    expect(nextIndex(items, 0, -1)).toBe(3);
  });
  it('starts from nothing at either end', () => {
    expect(nextIndex(items, -1, 1)).toBe(0);
    expect(nextIndex(items, items.length, -1)).toBe(3);
  });
  it('is -1 when nothing can be chosen', () => {
    expect(nextIndex([{ label: 'a', disabled: true }], -1, 1)).toBe(-1);
  });
});

describe('onMenuAsked', () => {
  /** A node with its menu asked for by `ask`; press(type, event) sends it an event. */
  function asked() {
    const heard = {};
    const ask = vi.fn();
    onMenuAsked({ addEventListener: (type, handler) => { heard[type] = handler; } }, ask);
    const press = (type, event = {}) => {
      const e = { target: button, clientX: 40, clientY: 50, preventDefault: vi.fn(), ...event };
      heard[type](e);
      return e;
    };
    return { ask, press };
  }
  const element = (tag) => ({ matches: (selector) => selector.split(', ').includes(tag), getBoundingClientRect: () => ({ left: 10, bottom: 30 }) });
  const button = element('button');
  const MENU = { key: 'ContextMenu' };

  it('a right click asks at the pointer', () => {
    const { ask, press } = asked();
    expect(press('contextmenu').preventDefault).toHaveBeenCalled();
    expect(ask.mock.calls).toEqual([[{ at: { x: 40, y: 50 }, byKey: false }]]);
  });

  it.each([['the Menu key', MENU], ['Shift+F10', { key: 'F10', shiftKey: true }]])('%s asks under what has the focus', (_, key) => {
    const { ask, press } = asked();
    press('keydown', key);
    expect(ask.mock.calls).toEqual([[{ at: { x: 10, y: 34 }, byKey: true }]]);
  });

  it('another key, F10 alone included, asks for nothing', () => {
    const { ask, press } = asked();
    expect(press('keydown', { key: 'F10' }).preventDefault).not.toHaveBeenCalled();
    press('keydown', { key: 'Enter' });
    expect(ask).not.toHaveBeenCalled();
  });

  it('a menu key\'s own contextmenu event asks no second time, and a later right click does', () => {
    vi.useFakeTimers();
    const { ask, press } = asked();
    press('keydown', MENU);
    press('contextmenu');
    expect(ask).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(SAME_KEY_PRESS_MS);
    press('contextmenu');
    expect(ask).toHaveBeenCalledTimes(2);
    vi.useRealTimers();
  });

  it.each(['input', 'textarea'])('leaves an %s its own right click and keys', (tag) => {
    const { ask, press } = asked();
    const target = element(tag);
    expect(press('contextmenu', { target }).preventDefault).not.toHaveBeenCalled();
    press('keydown', { target, ...MENU });
    expect(ask).not.toHaveBeenCalled();
  });
});
