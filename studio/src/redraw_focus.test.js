// redraw_focus.js: the focus, the caret and what is typed next stay where they
// were in a list of cards that is drawn again.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { ignoreHeldPress } from './dialog_focus.js';
import { redrawKeepingFocus } from './redraw_focus.js';

vi.mock('./dialog_focus.js', () => ({ ignoreHeldPress: vi.fn() }));

/** A box of a card, as far as the focus is concerned. */
function fakeBox(className, { value: text = '', defaultValue = text, type = 'text', id = '' } = {}) {
  let value = text;
  const caret = type === 'number' ? null : value.length;
  const box = {
    id, type, defaultValue, classList: [className], set: [],
    get value() { return value; },
    set value(to) { value = to; box.set.push(to); }, selectionStart: caret, selectionEnd: caret,
    selected: false,
    focus: () => { document.activeElement = box; },
    select: () => { box.selected = true; },
    setSelectionRange: (start, end) => { Object.assign(box, { selectionStart: start, selectionEnd: end }); },
  };
  return box;
}

/** The list: `cards` is each card's boxes, `bar` what is over them. */
function fakeList() {
  const nameOf = (box) => (box.id ? `#${box.id}` : `.${box.classList[0]}`);
  const finder = (boxes) => ({
    querySelectorAll: (sel) => boxes.filter((box) => nameOf(box) === sel),
    querySelector: (sel) => boxes.find((box) => nameOf(box) === sel) ?? null,
  });
  let cards = [];
  let bar = [];
  const list = {
    draw: (newCards, newBar = []) => {
      bar = newBar;
      cards = newCards.map((boxes) => {
        const card = finder(boxes);
        boxes.forEach((box) => { box.closest = () => card; });
        return Object.assign(card, { boxes });
      });
      bar.forEach((box) => { box.closest = () => null; });
      if (document.activeElement && !list.contains(document.activeElement)) document.activeElement = document.body;
    },
    contains: (el) => bar.includes(el) || cards.some((card) => card.boxes.includes(el)),
    querySelectorAll: (sel) => (sel === '.card' ? cards : finder(bar).querySelectorAll(sel)),
    querySelector: (sel) => finder(bar).querySelector(sel),
  };
  return list;
}

describe('a list drawn again (#2273)', () => {
  let list;
  beforeEach(() => {
    vi.stubGlobal('document', { activeElement: null, body: {} });
    list = fakeList();
  });
  afterEach(() => vi.unstubAllGlobals());

  /** Draws `before`, focuses `on`, and draws `after` as a change does. */
  function change(before, on, after) {
    list.draw(before);
    on.focus();
    redrawKeepingFocus(list, '.card', () => list.draw(after));
    return document.activeElement;
  }

  it('gives the focus to the same box of the same card, its caret where it was', () => {
    const [note, other] = [fakeBox('note', { value: 'Over the bridge' }), fakeBox('note')];
    note.setSelectionRange(4, 7);
    const again = fakeBox('note', { value: 'Over the bridge' });
    expect(change([[other], [note]], note, [[fakeBox('note')], [again]])).toBe(again);
    expect([again.selectionStart, again.selectionEnd]).toEqual([4, 7]);
  });

  it('selects a number that Tab came to, and types on behind one that was typed', () => {
    const number = (value, defaultValue) => fakeBox('kr-end-input', { type: 'number', value, defaultValue });
    const tabbedTo = number('7', '7');
    const drawn = number('7', '7');
    change([[tabbedTo]], tabbedTo, [[drawn]]);
    expect(drawn.selected).toBe(true);
    const typed = number('5', '7');
    const drawnTyped = number('5', '5');
    expect(change([[typed]], typed, [[drawnTyped]])).toBe(drawnTyped);
    expect(drawnTyped.selected).toBe(false);
    expect(drawnTyped.value).toBe('5');
    // Set again: that puts the caret behind it.
    expect(drawnTyped.set).toEqual(['', '5']);
  });

  it.each([
    ['the clip name when Reset has gone', 'kr-reset-btn', 'streak-clip-name-input'],
    ['the note when "Use on both" has gone', 'same-highlight-use-btn', 'streak-notes-input'],
  ])('goes on to %s, where a held Enter does nothing', (_, gone, next) => {
    ignoreHeldPress.mockClear();
    const [button, again, box] = [fakeBox(gone), fakeBox(gone), fakeBox(next)];
    expect(change([[button]], button, [[again, box]])).toBe(again);
    expect(ignoreHeldPress).not.toHaveBeenCalled();
    expect(change([[button]], button, [[box]])).toBe(box);
    expect(ignoreHeldPress).toHaveBeenCalledTimes(1);
  });

  it('leaves the caret of a box whose text changed', () => {
    const [note, again] = [fakeBox('note', { value: 'Over the bridge' }), fakeBox('note', { value: 'Rush' })];
    note.setSelectionRange(9, 12);
    expect(change([[note]], note, [[again]])).toBe(again);
    expect(again.selectionStart).toBe(4);
  });

  it('leaves the focus where the redraw itself put it', () => {
    const [button, note, again] = [fakeBox('use'), fakeBox('note'), fakeBox('use')];
    list.draw([[button, note]]);
    button.focus();
    redrawKeepingFocus(list, '.card', () => { list.draw([[again, note]]); note.focus(); });
    expect(document.activeElement).toBe(note);
  });

  it('finds what is over the cards by its id', () => {
    const [all, again] = [0, 1].map(() => fakeBox('', { id: 'select-all' }));
    list.draw([], [all]);
    all.focus();
    redrawKeepingFocus(list, '.card', () => list.draw([], [again]));
    expect(document.activeElement).toBe(again);
  });

  it('leaves the focus alone where the redraw kept it, and outside the list', () => {
    const kept = fakeBox('note', { value: 'x' });
    kept.setSelectionRange(0, 0);
    change([[kept]], kept, [[kept]]);
    expect(kept.selectionStart).toBe(0);
    const outside = fakeBox('search');
    outside.focus();
    redrawKeepingFocus(list, '.card', () => list.draw([[fakeBox('note')]]));
    // The fake page drops what is not in the list; nothing in it was focused.
    expect(list.contains(document.activeElement)).toBe(false);
  });
});
