import { describe, it, expect, beforeAll } from 'vitest';

// The OK button is red only for a destructive confirm (#880).

function fakeElement() {
  const classes = new Set();
  return {
    textContent: '',
    style: {},
    addEventListener: () => {},
    after: () => {},
    focus: () => {},
    classList: {
      toggle: (c, on) => (on ? classes.add(c) : classes.delete(c)),
      contains: (c) => classes.has(c),
    },
  };
}

const els = {
  '#themed-confirm-modal': fakeElement(),
  '#themed-confirm-title': fakeElement(),
  '#themed-confirm-ok-btn': fakeElement(),
  '#themed-confirm-cancel-btn': fakeElement(),
};
globalThis.document = { querySelector: (sel) => els[sel] || null, createElement: fakeElement };
const { initThemedConfirm, themedConfirm } = await import('./themed_confirm.js');

describe('themedConfirm OK colour', () => {
  const ok = els['#themed-confirm-ok-btn'];
  beforeAll(() => initThemedConfirm());

  it('uses the accent colour by default', () => {
    themedConfirm('Start anyway?');
    expect(ok.classList.contains('primary-btn')).toBe(true);
    expect(ok.classList.contains('danger-btn')).toBe(false);
  });

  it('is red for a destructive one, and back to accent for the next', () => {
    themedConfirm('Delete 3 takes?', { destructive: true });
    expect(ok.classList.contains('danger-btn')).toBe(true);
    expect(ok.classList.contains('primary-btn')).toBe(false);
    themedConfirm('Rescan them now?');
    expect(ok.classList.contains('danger-btn')).toBe(false);
    expect(ok.classList.contains('primary-btn')).toBe(true);
  });
});

describe('themedConfirm details', () => {
  const made = [];
  beforeAll(() => {
    globalThis.document.createElement = () => {
      const e = fakeElement();
      e.children = [];
      e.append = (...c) => e.children.push(...c);
      e.replaceChildren = (...c) => { e.children = c; };
      made.push(e);
      return e;
    };
    els['#themed-confirm-message'] = fakeElement();
    initThemedConfirm();
  });

  it('draws an array of second lines one line each (#1963)', () => {
    const details = made.find((e) => e.id === 'themed-confirm-details');
    themedConfirm('Remove?', { details: [{ primary: 'a.dem', secondary: ['Remove: C:\\x', 'Keep: C:\\y'] }, { primary: 'b.dem', secondary: 'one line' }] });
    expect(details.children.map((entry) => entry.children.map((c) => c.textContent)))
      .toEqual([['a.dem', 'Remove: C:\\x', 'Keep: C:\\y'], ['b.dem', 'one line']]);
  });

  it('draws a destructive choice red, a primary one in the accent colour, and the rest plain (#1981)', () => {
    const choices = made.find((e) => e.id === 'themed-confirm-choices');
    themedConfirm('Batch running', {
      choices: [
        { id: 'cancel', label: 'Cancel', destructive: true },
        { id: 'close', label: 'Close', primary: true },
        { id: 'other', label: 'Other' },
      ],
    });
    expect(choices.children.map((b) => b.className)).toEqual(['danger-btn', 'primary-btn', '']);
  });
});
