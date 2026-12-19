import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { isThemedConfirmOpen } from './themed_confirm.js';
import { askAnalyzerDemo } from './analyzer_demo_choice_dialog.js';

// A page just big enough for the dialog: elements that hold children and
// listeners, a body, and a window that takes key listeners.
function fakeElement(tag) {
  const listeners = {};
  const el = {
    tag, className: '', children: [], textContent: '', style: {}, attrs: {}, removed: false, focused: false,
    append(...kids) { el.children.push(...kids); },
    remove() { el.removed = true; },
    setAttribute(k, v) { el.attrs[k] = v; },
    addEventListener(type, fn) { (listeners[type] ||= []).push(fn); },
    click() { (listeners.click || []).forEach((f) => f()); },
    focus() { el.focused = true; document.activeElement = el; },
    querySelector(sel) { return sel === 'button' ? el.children.find((c) => c.tag === 'button') || null : null; },
  };
  return el;
}

vi.mock('./themed_confirm.js', () => ({ isThemedConfirmOpen: vi.fn(() => false) }));

let keys;
beforeEach(() => {
  keys = [];
  vi.stubGlobal('document', {
    createElement: fakeElement,
    body: fakeElement('body'),
    activeElement: null,
    querySelectorAll: () => [],
  });
  vi.stubGlobal('window', {
    addEventListener: (t, fn) => keys.push(fn),
    removeEventListener: (t, fn) => { keys = keys.filter((f) => f !== fn); },
  });
});
afterEach(() => vi.unstubAllGlobals());

const list = (modal) => modal.children[0].children.find((c) => c.className === 'analyzer-choice-list');
const buttonsOf = (modal) => modal.children[0].children.find((c) => c.className === 'analyzer-choice-buttons');

describe('askAnalyzerDemo', () => {
  it('lists the demos, focuses the first and picks the clicked one', async () => {
    const q = askAnalyzerDemo(['D:\\d\\a.dem', 'D:\\d\\b.dem']);
    const modal = document.body.children[0];
    expect(list(modal).children).toHaveLength(2);
    expect(list(modal).children[0].focused).toBe(true);
    list(modal).children[1].click();
    expect(await q.answer).toEqual({ kind: 'pick', path: 'D:\\d\\b.dem' });
    expect(modal.removed).toBe(true);
    expect(keys).toHaveLength(0);
  });

  it('demos added while open join the list once each', () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    q.add(['b.dem', 'c.dem']);
    expect(q.list()).toEqual(['a.dem', 'b.dem', 'c.dem']);
    expect(list(document.body.children[0]).children).toHaveLength(3);
  });

  it('the Studio button answers studio and Cancel answers cancel', async () => {
    const a = askAnalyzerDemo(['a.dem', 'b.dem']);
    buttonsOf(document.body.children[0]).children[0].click();
    expect(await a.answer).toEqual({ kind: 'studio' });
    const b = askAnalyzerDemo(['a.dem', 'b.dem']);
    buttonsOf(document.body.children[1]).children[1].click();
    expect(await b.answer).toEqual({ kind: 'cancel' });
  });

  it('Esc cancels even with another dialog open beneath, and stops the key there', async () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    const stop = vi.fn();
    document.querySelectorAll = () => [fakeElement('div')];
    keys[0]({ key: 'Escape', stopPropagation: stop });
    expect(await q.answer).toEqual({ kind: 'cancel' });
    expect(stop).toHaveBeenCalled();
  });

  it('Tab wraps inside the dialog and closing puts focus back', async () => {
    const opener = fakeElement('button');
    opener.focus();
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    const modal = document.body.children[0];
    const cancel = buttonsOf(modal).children[1];
    cancel.focus();
    const tab = { key: 'Tab', shiftKey: false, preventDefault: vi.fn() };
    keys[0](tab);
    expect(document.activeElement).toBe(list(modal).children[0]);
    keys[0]({ key: 'Tab', shiftKey: true, preventDefault: vi.fn() });
    expect(document.activeElement).toBe(cancel);
    cancel.click();
    await q.answer;
    expect(document.activeElement).toBe(opener);
  });

  it('with a confirm box above it, Esc leaves the question open and Tab is not wrapped', () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    const modal = document.body.children[0];
    isThemedConfirmOpen.mockReturnValue(true);
    buttonsOf(modal).children[1].focus();
    const tab = { key: 'Tab', shiftKey: false, preventDefault: vi.fn() };
    keys[0](tab);
    keys[0]({ key: 'Escape', stopPropagation: vi.fn() });
    isThemedConfirmOpen.mockReturnValue(false);
    expect(modal.removed).toBe(false);
    expect(tab.preventDefault).not.toHaveBeenCalled();
    expect(q.list()).toHaveLength(2);
  });

  it('Tab with focus outside the dialog goes to the first demo', () => {
    askAnalyzerDemo(['a.dem', 'b.dem']);
    const modal = document.body.children[0];
    document.activeElement = fakeElement('div');
    keys[0]({ key: 'Tab', shiftKey: false, preventDefault: vi.fn() });
    expect(document.activeElement).toBe(list(modal).children[0]);
  });

  it('add says how many demos were new', () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    expect(q.add(['b.dem', 'c.dem'])).toBe(1);
    expect(q.add(['c.dem'])).toBe(0);
  });

  it('Esc cancels', async () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    keys[0]({ key: 'Escape' });
    expect(await q.answer).toEqual({ kind: 'cancel' });
  });
});
