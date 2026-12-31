// plain_window.js: a window's Close button and Esc do the same, and the
// keyboard goes back to where it was.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createPlainWindow } from './plain_window.js';

function fakeElement({ box = null } = {}) {
  const listeners = {};
  const el = {
    style: { display: '' },
    isConnected: true,
    addEventListener: (type, fn) => { listeners[type] = fn; },
    click: () => listeners.click(),
    querySelector: () => box,
    contains: (other) => other === el || other === box,
    getClientRects: () => (el.style.display === 'none' ? [] : [{}]),
    focus: () => { document.activeElement = el; },
  };
  return el;
}

describe('a window with a Close button (#2273)', () => {
  let modal;
  let box;
  let closeBtn;
  let opener;
  let pressEsc;
  let onClose;
  let view;

  beforeEach(() => {
    box = fakeElement();
    modal = fakeElement({ box });
    modal.style.display = 'none';
    closeBtn = fakeElement();
    opener = fakeElement();
    vi.stubGlobal('document', {
      activeElement: opener,
      body: fakeElement(),
      querySelectorAll: () => [modal],
      addEventListener: (type, fn) => {
        pressEsc = () => fn({ key: 'Escape', repeat: false, defaultPrevented: false, stopImmediatePropagation: () => {} });
      },
    });
    vi.stubGlobal('getComputedStyle', () => ({ zIndex: '1000' }));
    onClose = vi.fn();
    view = createPlainWindow(modal, closeBtn, { onClose });
  });
  afterEach(() => vi.unstubAllGlobals());

  it.each([['its button', () => closeBtn.click()], ['Esc', () => pressEsc()]])('%s closes it and gives the focus back', (_, close) => {
    view.open();
    expect(modal.style.display).toBe('flex');
    expect(document.activeElement).toBe(box);
    close();
    expect(modal.style.display).toBe('none');
    expect(document.activeElement).toBe(opener);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('opens on the control given, and closed from code runs no onClose', () => {
    view.open(closeBtn);
    expect(document.activeElement).toBe(closeBtn);
    view.close();
    expect(modal.style.display).toBe('none');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('does nothing on Esc while closed', () => {
    pressEsc();
    expect(onClose).not.toHaveBeenCalled();
  });
});
