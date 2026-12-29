import { describe, it, expect, vi } from 'vitest';
import { textBoxItems, textFor } from './text_box_menu.js';
import { STRINGS } from './strings.js';

const S = STRINGS.TEXT_BOX_MENU;
const act = { cut: vi.fn(), copy: vi.fn(), paste: vi.fn(), selectAll: vi.fn() };
const box = { selected: 'anzio', empty: false, readOnly: false, secret: false };

/** Each item's reason for being dimmed, or false. */
const dimmed = (state) => Object.fromEntries(textBoxItems({ ...box, ...state }, act)
  .filter((item) => !item.separator).map((item) => [item.label, item.disabled || false]));

describe('textBoxItems', () => {
  it('offers everything on a box with text selected', () => {
    expect(dimmed({})).toEqual({ [S.CUT]: false, [S.COPY]: false, [S.PASTE]: false, [S.SELECT_ALL]: false });
  });
  it('has nothing to cut or copy with no text selected', () => {
    expect(dimmed({ selected: '' })).toEqual({
      [S.CUT]: S.NOTHING_SELECTED, [S.COPY]: S.NOTHING_SELECTED, [S.PASTE]: false, [S.SELECT_ALL]: false,
    });
  });
  it('only pastes into an empty box', () => {
    expect(dimmed({ selected: '', empty: true })[S.SELECT_ALL]).toBe(S.EMPTY);
    expect(dimmed({ selected: '', empty: true })[S.PASTE]).toBe(false);
  });
  it('copies from a read-only box but never changes it', () => {
    expect(dimmed({ readOnly: true })).toEqual({
      [S.CUT]: S.READ_ONLY, [S.COPY]: false, [S.PASTE]: S.READ_ONLY, [S.SELECT_ALL]: false,
    });
  });
  it('never puts a password on the clipboard', () => {
    expect(dimmed({ secret: true })).toEqual({
      [S.CUT]: S.SECRET, [S.COPY]: S.SECRET, [S.PASTE]: false, [S.SELECT_ALL]: false,
    });
  });
});

describe('textFor', () => {
  it('puts lines side by side in a one-line box', () => {
    expect(textFor({ tagName: 'INPUT' }, 'a\r\nb\nc')).toBe('a b c');
  });
  it('keeps them in a box with several lines', () => {
    expect(textFor({ tagName: 'TEXTAREA' }, 'a\r\nb')).toBe('a\r\nb');
  });
});
