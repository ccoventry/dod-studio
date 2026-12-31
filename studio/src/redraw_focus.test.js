// redraw_focus.js: the focus, the caret and what is typed next stay where they
// were in a list of cards that is drawn again, which waits for a box being typed in.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { ignoreHeldPress } from './dialog_focus.js';
import { wireClipName } from './highlight_fields.js';
import { redrawKeepingFocus, waitsForTyping } from './redraw_focus.js';

vi.mock('./dialog_focus.js', () => ({ ignoreHeldPress: vi.fn() }));

/** A box of a card, as far as the focus is concerned. */
function fakeBox(className, { value: text = '', defaultValue = text, type = 'text', id = '' } = {}) {
  let value = text;
  const caret = type === 'number' ? null : value.length;
  const heard = [];
  const box = {
    id, type, defaultValue, classList: [className], set: [],
    addEventListener: (kind, fn) => { if (kind === 'blur') heard.push(fn); },
    /** The box or its window loses the focus; `next` is the active one after that. */
    blurTo: (next) => { document.activeElement = next; heard.forEach((fn) => fn()); },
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

  it('types on behind an entered number through every redraw, until the box is left (#2646)', () => {
    const [typed, entered, landed, left] = [['1', '12'], ['1'], ['1'], ['1']]
      .map(([value, defaultValue = value]) => fakeBox('kr-end-input', { type: 'number', value, defaultValue }));
    // The window loses the focus, which enters the 1 and draws the list; then takes land.
    change([[typed]], typed, [[entered]]);
    entered.blurTo(entered);
    change([[entered]], entered, [[landed]]);
    expect([landed.selected, landed.set]).toEqual([false, ['', '1']]);
    // Left and come back to with Tab: the number is selected again.
    landed.blurTo(document.body);
    change([[landed]], landed, [[left]]);
    expect(left.selected).toBe(true);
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

describe('a redraw for a take or a render that lands (#2273)', () => {
  let list;
  let redraw;
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('document', { activeElement: null, body: {}, querySelector: () => null });
    list = fakeList();
    redraw = vi.fn();
  });
  afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

  /** A box as typed in, or not yet, that can be left for `next`. */
  function typingBox(className, options) {
    const heard = [];
    const box = fakeBox(className, options);
    box.addEventListener = (type, fn) => { if (type === 'blur') heard.push(fn); };
    box.leaveFor = (next) => {
      document.activeElement = next;
      heard.splice(0).forEach((fn) => fn());
      vi.runAllTimers();
    };
    return box;
  }
  const number = (value) => typingBox('kr-end-input', { type: 'number', value, defaultValue: '7' });
  const waits = () => waitsForTyping(list, '.card', redraw);

  it.each([
    ['Kill Range', () => number('1')],
    ['clip name', () => typingBox('streak-clip-name-input', { value: 'Ace o', defaultValue: 'Ace' })],
    ['clip name emptied', () => typingBox('streak-clip-name-input', { value: '', defaultValue: 'Ace' })],
  ])('waits until a %s being typed is left, and comes once for all that landed', (_, boxOf) => {
    const box = boxOf();
    list.draw([[box]]);
    box.focus();
    expect([waits(), waits()]).toEqual([true, true]);
    vi.runAllTimers();
    expect(redraw).not.toHaveBeenCalled();
    box.leaveFor(document.body);
    expect(redraw).toHaveBeenCalledTimes(1);
  });

  it('tells a clip name being typed from one that was entered', () => {
    const heard = {};
    const box = Object.assign(typingBox('streak-clip-name-input'), { addEventListener: (type, fn) => { heard[type] = fn; } });
    wireClipName({ querySelector: () => box }, { demo: { name: 'a.dem' }, streak: { clipName: 'Ace', kills: [] }, onChange: () => {} });
    list.draw([[box]]);
    box.focus();
    expect(waits()).toBe(false);
    box.value = 'Ace two ';
    heard.input({ target: box });
    expect(waits()).toBe(true);
    heard.change({ target: box });
    heard.blur();
    expect([box.value, waits()]).toEqual(['Ace two', false]);
  });

  it('waits on for the next box when that is typed in by then', () => {
    const [box, next] = [number('1'), number('2')];
    list.draw([[box, next]]);
    box.focus();
    waits();
    box.leaveFor(next);
    expect(redraw).not.toHaveBeenCalled();
    next.leaveFor(document.body);
    expect(redraw).toHaveBeenCalledTimes(1);
  });

  it('goes on when the window loses the focus and gets it back in the same box', () => {
    const box = number('1');
    list.draw([[box]]);
    box.focus();
    waits();
    box.leaveFor(box);
    expect(redraw).not.toHaveBeenCalled();
    box.leaveFor(document.body);
    expect(redraw).toHaveBeenCalledTimes(1);
  });

  it('is not needed any more once the cards were drawn again', () => {
    const box = number('1');
    list.draw([[box]]);
    box.focus();
    waits();
    list.draw([[number('7')]]);
    box.leaveFor(document.body);
    expect(redraw).not.toHaveBeenCalled();
  });

  it("doesn't wait for a box nothing is typed in, a note, which is saved with each key, or a box elsewhere", () => {
    const note = fakeBox('streak-notes-input', { type: 'textarea', value: 'Over', defaultValue: '' });
    const all = fakeBox('', { id: 'search', value: 'x', defaultValue: '' });
    list.draw([[number('7'), note]], [all]);
    for (const box of [list.querySelectorAll('.card')[0].boxes[0], note, all, number('1')]) {
      box.focus();
      expect(waits()).toBe(false);
    }
  });
});
