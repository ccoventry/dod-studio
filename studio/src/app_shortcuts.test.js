import { describe, it, expect, vi } from 'vitest';
import { startAppShortcuts } from './app_shortcuts.js';

const openFor = vi.hoisted(() => vi.fn());
vi.mock('./text_box_menu.js', () => ({ createTextBoxMenu: () => ({ openFor }) }));

/** A key event as the page gets it: Node has Event but no KeyboardEvent. */
function key(init) {
  return Object.assign(new Event('keydown', { cancelable: true }), { ctrlKey: false, metaKey: false, ...init });
}

/** A window that takes listeners, and a document whose File menu buttons
 *  record their clicks. */
function app(dialogOpen) {
  const buttons = {
    '#new-session-btn': { click: vi.fn() },
    '#load-project-btn': { click: vi.fn() },
    '#save-project-btn': { click: vi.fn() },
  };
  const doc = { querySelector: (sel) => buttons[sel] ?? null };
  const win = new EventTarget();
  startAppShortcuts({ win, doc, dialogOpen });
  return { win, buttons };
}

const SHORTCUTS = [
  ['n', '#new-session-btn'],
  ['o', '#load-project-btn'],
  ['s', '#save-project-btn'],
];

describe('Ctrl+N, Ctrl+O and Ctrl+S (#2253)', () => {
  it.each(SHORTCUTS)('Ctrl+%s clicks its File menu button when no dialog is up', (letter, button) => {
    const { win, buttons } = app(() => false);
    win.dispatchEvent(key({ key: letter, ctrlKey: true }));
    expect(buttons[button].click).toHaveBeenCalledTimes(1);
  });

  it.each(SHORTCUTS)('Ctrl+%s clicks nothing while a dialog is up, since the File menu is under it', (letter) => {
    const { win, buttons } = app(() => true);
    win.dispatchEvent(key({ key: letter, ctrlKey: true }));
    for (const b of Object.values(buttons)) expect(b.click).not.toHaveBeenCalled();
  });

  it.each(SHORTCUTS)("Ctrl+%s still keeps WebView2's own action off while a dialog is up", (letter) => {
    const { win } = app(() => true);
    const event = key({ key: letter, ctrlKey: true });
    win.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });
});

describe('a right click', () => {
  const rightClick = () => new Event('contextmenu', { cancelable: true });

  it("is offered to the text box menu, and the browser's own never shows", () => {
    const { win } = app(() => false);
    const event = rightClick();
    win.dispatchEvent(event);
    expect(openFor).toHaveBeenLastCalledWith(event);
    expect(event.defaultPrevented).toBe(true);
  });

  it('that a row has answered with its own menu opens no second one', () => {
    const { win } = app(() => false);
    openFor.mockClear();
    const event = rightClick();
    event.preventDefault();
    win.dispatchEvent(event);
    expect(openFor).not.toHaveBeenCalled();
  });
});
