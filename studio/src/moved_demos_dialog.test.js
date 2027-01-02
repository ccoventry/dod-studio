import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

const { askMovedDemos } = await import('./moved_demos_dialog.js');

// A page just big enough for the list: elements that hold children and
// listeners, a body, and a window that takes key listeners.
function fakeElement(tag) {
  const el = {
    tag, className: '', children: [], textContent: '', style: {}, removed: false,
    classList: { add() {} },
    append(...kids) { el.children.push(...kids); },
    remove() { el.removed = true; },
    setAttribute() {},
    addEventListener() {},
    focus() {},
    isConnected: true,
    getClientRects: () => [{}],
  };
  return el;
}

let keys;
beforeEach(() => {
  keys = [];
  vi.stubGlobal('document', { createElement: fakeElement, body: fakeElement('body'), querySelectorAll: () => [] });
  vi.stubGlobal('window', {
    addEventListener: (t, fn) => keys.push(fn),
    removeEventListener: (t, fn) => { keys = keys.filter((f) => f !== fn); },
  });
});
afterEach(() => vi.unstubAllGlobals());

const ask = () => askMovedDemos([{ primary: 'a.dem' }, { primary: 'b.dem' }], {
  title: 'Found', message: 'Use them?', cancelLabel: 'Cancel',
});

describe('askMovedDemos and Esc', () => {
  it('a held Esc\'s repeat leaves it open: the first press closed a box above it', async () => {
    const q = ask();
    let answered = false;
    q.then(() => { answered = true; });
    keys[0]({ key: 'Escape', repeat: true });
    await Promise.resolve();
    expect(answered).toBe(false);
    expect(document.body.children[0].removed).toBe(false);
    keys[0]({ key: 'Escape', stopImmediatePropagation: () => {} });
    expect(await q).toEqual([]);
    expect(keys).toHaveLength(0);
  });
});
