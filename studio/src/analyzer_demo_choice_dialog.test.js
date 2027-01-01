import { readFileSync } from 'node:fs';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { isThemedConfirmOpen } from './themed_confirm.js';
import { askAnalyzerDemo } from './analyzer_demo_choice_dialog.js';
import { closeOnEscapeWhileOpen } from './dialog_focus.js';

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
let unsavedModal;
beforeEach(() => {
  keys = [];
  unsavedModal = fakeElement('div');
  unsavedModal.style.display = 'none';
  vi.stubGlobal('document', {
    createElement: fakeElement,
    body: fakeElement('body'),
    activeElement: null,
    querySelectorAll: () => [],
    querySelector: (sel) => (sel === '#unsaved-changes-modal' ? unsavedModal : null),
  });
  vi.stubGlobal('window', {
    addEventListener: (t, fn) => keys.push(fn),
    removeEventListener: (t, fn) => { keys = keys.filter((f) => f !== fn); },
  });
});
afterEach(() => vi.unstubAllGlobals());

const list = (modal) => modal.children[0].children.find((c) => c.className === 'analyzer-choice-list');
const buttonsOf = (modal) => modal.children[0].children.find((c) => c.className === 'analyzer-choice-buttons');

/** Esc, to each listener on the window in turn until one stops it there, as the browser does. */
function pressEsc() {
  let stopped = false;
  const e = { key: 'Escape', stopPropagation() {}, stopImmediatePropagation() { stopped = true; } };
  for (const hear of [...keys]) if (!stopped) hear(e);
}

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

  it('Esc cancels, and leaves a window that opened beneath it open', async () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    const beneath = Object.assign(fakeElement('div'), { isConnected: true, getClientRects: () => [{}] });
    const closeBeneath = vi.fn();
    closeOnEscapeWhileOpen(beneath, closeBeneath);
    pressEsc();
    expect(await q.answer).toEqual({ kind: 'cancel' });
    expect(closeBeneath).not.toHaveBeenCalled();
    pressEsc();
    expect(closeBeneath).toHaveBeenCalledTimes(1);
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

  describe.each([
    ['a confirm box', (open) => isThemedConfirmOpen.mockReturnValue(open)],
    ['the unsaved-changes prompt', (open) => { unsavedModal.style.display = open ? 'flex' : 'none'; }],
  ])('with %s above it', (_what, setAbove) => {
    afterEach(() => setAbove(false));
    const press = (key) => {
      const e = { key, shiftKey: false, preventDefault: vi.fn(), stopPropagation: vi.fn() };
      keys[0](e);
      return e;
    };

    it('Esc leaves the question open and Tab is not wrapped', () => {
      const q = askAnalyzerDemo(['a.dem', 'b.dem']);
      const modal = document.body.children[0];
      setAbove(true);
      buttonsOf(modal).children[1].focus();
      const tab = press('Tab');
      press('Escape');
      expect(modal.removed).toBe(false);
      expect(tab.preventDefault).not.toHaveBeenCalled();
      expect(q.list()).toHaveLength(2);
    });

    it('Enter and Space do not press the button left focused beneath', () => {
      askAnalyzerDemo(['a.dem', 'b.dem']);
      setAbove(true);
      for (const key of ['Enter', ' ']) {
        const e = press(key);
        expect(e.preventDefault).toHaveBeenCalled();
        expect(e.stopPropagation).toHaveBeenCalled();
      }
    });

    it('Enter on the dialog above still works', () => {
      askAnalyzerDemo(['a.dem', 'b.dem']);
      setAbove(true);
      fakeElement('button').focus();
      expect(press('Enter').preventDefault).not.toHaveBeenCalled();
    });

    it('it does not take the focus when it opens', () => {
      const button = fakeElement('button');
      button.focus();
      setAbove(true);
      askAnalyzerDemo(['a.dem', 'b.dem']);
      expect(document.activeElement).toBe(button);
    });
  });

  it('Enter with focus left in the window beneath presses nothing there and goes to the first demo', () => {
    askAnalyzerDemo(['a.dem', 'b.dem']);
    const modal = document.body.children[0];
    fakeElement('button').focus();
    const enter = { key: 'Enter', preventDefault: vi.fn(), stopPropagation: vi.fn() };
    keys[0](enter);
    expect(enter.preventDefault).toHaveBeenCalled();
    expect(document.activeElement).toBe(list(modal).children[0]);
    const again = { key: 'Enter', preventDefault: vi.fn(), stopPropagation: vi.fn() };
    keys[0](again);
    expect(again.preventDefault).not.toHaveBeenCalled();
    expect(modal.removed).toBe(false);
  });

  it('is drawn over every window but the unsaved-changes prompt and the confirm box', () => {
    const css = readFileSync(new URL('./styles.css', import.meta.url), 'utf8');
    // One rule each: a second one later in the file would win over the first.
    const level = (sel) => {
      const rules = [...css.matchAll(new RegExp(`(?:^|\\n)${sel} \\{[^}]*z-index: (\\d+);`, 'g'))];
      expect(rules, sel).toHaveLength(1);
      return Number(rules[0][1]);
    };
    const order = ['\\.modal', '#movie-copy-modal', '#clear-all-modal', '#analyzer-choice-modal', '#unsaved-changes-modal', '#themed-confirm-modal'].map(level);
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(new Set(order).size).toBe(order.length);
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

  it('a held Esc\'s repeat leaves it open: the first press closed a box above it', async () => {
    const q = askAnalyzerDemo(['a.dem', 'b.dem']);
    const modal = document.body.children[0];
    let answered = false;
    q.answer.then(() => { answered = true; });
    keys[0]({ key: 'Escape', repeat: true, stopPropagation: vi.fn(), preventDefault: vi.fn() });
    await Promise.resolve();
    expect(answered).toBe(false);
    expect(modal.removed).toBe(false);
    expect(keys).toHaveLength(1);
    keys[0]({ key: 'Escape' });
    expect(await q.answer).toEqual({ kind: 'cancel' });
  });
});
