import { describe, it, expect, vi } from 'vitest';
import { pasteInto, textBoxItems, textFor } from './text_box_menu.js';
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
  it('drops the line break at the end of the copied text in a one-line box', () => {
    expect(textFor({ tagName: 'INPUT' }, 'D:\\demos\r\n')).toBe('D:\\demos');
  });
  it('keeps the lines in a box with several, without their carriage returns', () => {
    expect(textFor({ tagName: 'TEXTAREA' }, 'a\r\nb\r\n')).toBe('a\nb\n');
  });
});

describe('pasteInto', () => {
  /** Pastes what `readClipboard` gives into a box, focused unless said otherwise. */
  async function paste(readClipboard, { focused = true, inserted = true, tagName = 'INPUT' } = {}) {
    const execCommand = vi.fn(() => inserted);
    const box = { tagName, ownerDocument: { execCommand } };
    box.ownerDocument.activeElement = focused ? box : {};
    const toast = vi.fn();
    await pasteInto(box, { readClipboard, toast });
    return { execCommand, toast };
  }

  it('types the text into the box', async () => {
    const { execCommand, toast } = await paste(async () => 'dod_flash');
    expect(execCommand.mock.calls).toEqual([['insertText', false, 'dod_flash']]);
    expect(toast).not.toHaveBeenCalled();
  });
  it('gives a box with several lines all of them at once, as text and not as markup', async () => {
    const { execCommand } = await paste(async () => '<b>a</b>\r\n&amp;', { tagName: 'TEXTAREA' });
    expect(execCommand.mock.calls).toEqual([['insertHTML', false, '&lt;b&gt;a&lt;/b&gt;\n&amp;amp;']]);
  });
  it('marks a line break at the end of several lines, for the cursor to go after it', async () => {
    const { execCommand } = await paste(async () => 'a\nb\n', { tagName: 'TEXTAREA' });
    expect(execCommand.mock.calls).toEqual([['insertHTML', false, 'a\nb\n<br class="Apple-interchange-newline">']]);
  });
  it.each([['no text', null], ['only a line break', '\r\n']])('leaves the box alone when the clipboard holds %s, and says so', async (_, held) => {
    const { execCommand, toast } = await paste(async () => held);
    expect(execCommand).not.toHaveBeenCalled();
    expect(toast).toHaveBeenCalledWith(S.NO_TEXT, 'info');
  });
  it('says why the clipboard could not be read', async () => {
    const { toast } = await paste(async () => { throw 'another program is using it'; });
    expect(toast).toHaveBeenCalledWith(S.readFailed('another program is using it'), 'error');
  });
  it('types nothing into another box when the focus moved during the read', async () => {
    const { execCommand, toast } = await paste(async () => 'x', { focused: false });
    expect(execCommand).not.toHaveBeenCalled();
    expect(toast).toHaveBeenCalledWith(S.PASTE_FAILED, 'error');
  });
  it('says so when the box took nothing', async () => {
    const { toast } = await paste(async () => 'x', { inserted: false });
    expect(toast).toHaveBeenCalledWith(S.PASTE_FAILED, 'error');
  });
});
