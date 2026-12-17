import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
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
    focus() { el.focused = true; },
    querySelector(sel) { return sel === 'button' ? el.children.find((c) => c.tag === 'button') || null : null; },
  };
  return el;
}

let keys;
beforeEach(() => {
  keys = [];
  vi.stubGlobal('document', {
    createElement: fakeElement,
    body: fakeElement('body'),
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

  it('Esc cancels', async () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    keys[0]({ key: 'Escape' });
    expect(await q.answer).toEqual({ kind: 'cancel' });
  });
});
