// context_menu.js: which scrolls of the page close an open menu.

import { describe, it, expect, vi } from 'vitest';
import { createContextMenu } from './context_menu.js';

/** An element at `top` in the window, as far as an open menu asks about one. */
function fakeElement(top = 0) {
  const el = {
    top, isConnected: true, style: {}, children: [],
    classList: { add() {}, toggle() {} },
    setAttribute() {}, addEventListener() {}, focus() {},
    appendChild: (child) => { el.children.push(child); },
    contains: (other) => other === el || el.children.includes(other),
    remove: () => { el.isConnected = false; },
    getBoundingClientRect: () => ({ left: 10, top: el.top, width: 100, height: 20 }),
  };
  return el;
}

/** A menu open on `row`, by its ⋯ `button`, and `send(type)` for an event of the list around it. */
function openMenu() {
  const [row, button, list] = [fakeElement(200), fakeElement(205), fakeElement(100)];
  const heard = {};
  const target = { addEventListener: (type, fn) => { heard[type] = fn; }, removeEventListener: (type) => { delete heard[type]; } };
  const doc = {
    ...target, defaultView: { innerWidth: 800, innerHeight: 600, addEventListener() {}, removeEventListener() {} },
    activeElement: button, body: fakeElement(), createElement: () => fakeElement(), elementFromPoint: () => row,
  };
  const menu = createContextMenu({ doc });
  const onClose = vi.fn();
  menu.open({ at: { x: 10, y: 226 }, items: [{ label: 'Watch' }], onClose });
  return { menu, row, button, onClose, send: (type) => heard[type]?.({ type, target: list }) };
}

describe('an open menu and a scroll of the page', () => {
  it('stays when the scroll held its row still, as something above it changed height (#2273)', () => {
    const { menu, send, onClose } = openMenu();
    send('scroll');
    expect(menu.isOpen()).toBe(true);
    expect(onClose).not.toHaveBeenCalled();
  });

  it.each(['row', 'button'])('closes when the scroll moved its %s', (what) => {
    const open = openMenu();
    open[what].top -= 40;
    open.send('scroll');
    expect(open.menu.isOpen()).toBe(false);
    expect(open.onClose).toHaveBeenCalledTimes(1);
  });

  it('closes on a scroll once its row was drawn anew', () => {
    const { menu, row, send } = openMenu();
    row.isConnected = false;
    send('scroll');
    expect(menu.isOpen()).toBe(false);
  });

  it('closes on the wheel, before anything has moved', () => {
    const { menu, send } = openMenu();
    send('wheel');
    expect(menu.isOpen()).toBe(false);
  });
});
