import { describe, it, expect, beforeAll, vi } from 'vitest';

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
// The window's capturing keydown listeners, for Esc.
const keyListeners = new Set();
globalThis.window = {
  addEventListener: (type, fn, capture) => { if (type === 'keydown' && capture) keyListeners.add(fn); },
  removeEventListener: (type, fn) => { if (type === 'keydown') keyListeners.delete(fn); },
};
// As a browser does on one node: stopImmediatePropagation keeps the key from
// the listeners after the one that called it.
function pressKey(key) {
  const e = {
    key,
    defaultPrevented: false,
    stopped: false,
    stoppedHere: false,
    preventDefault() { this.defaultPrevented = true; },
    stopPropagation() { this.stopped = true; },
    stopImmediatePropagation() { this.stopped = true; this.stoppedHere = true; },
  };
  for (const fn of [...keyListeners]) {
    fn(e);
    if (e.stoppedHere) break;
  }
  return e;
}
const { drawOverQuestion, initThemedConfirm, themedConfirm, isThemedConfirmOpen, dismissThemedConfirm, wouldStayUnanswered } = await import('./themed_confirm.js');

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

// Esc closes the box as Cancel would (part of #2273), and only while Cancel is shown.
describe('themedConfirm Esc', () => {
  beforeAll(() => initThemedConfirm());
  const answerSoon = (promise) => Promise.race([promise, new Promise((r) => setTimeout(() => r('open'), 0))]);

  it('answers false and closes the box, and the key goes no further', async () => {
    const answer = themedConfirm('Delete 3 takes?', { destructive: true });
    const e = pressKey('Escape');
    expect(await answerSoon(answer)).toBe(false);
    expect(isThemedConfirmOpen()).toBe(false);
    expect(els['#themed-confirm-modal'].style.display).toBe('none');
    expect(e.defaultPrevented && e.stopped).toBe(true);
  });

  it('is not heard by a dialog whose own listener on the window was added after the box opened', async () => {
    const answer = themedConfirm('Delete 3 takes?');
    // A dialog opened beneath the box meanwhile (the Analyzer's choice, for
    // files from Explorer), closing on Esc when no box is open.
    const beneath = vi.fn((e) => e.key === 'Escape' && !isThemedConfirmOpen());
    globalThis.window.addEventListener('keydown', beneath, true);
    try {
      pressKey('Escape');
      expect(await answerSoon(answer)).toBe(false);
      expect(beneath).not.toHaveBeenCalled();
    } finally {
      globalThis.window.removeEventListener('keydown', beneath, true);
    }
  });

  it('answers false for a question with choices, as its Cancel button does', async () => {
    const answer = themedConfirm('Batch running', { choices: [{ id: 'close', label: 'Close' }] });
    pressKey('Escape');
    expect(await answerSoon(answer)).toBe(false);
  });

  it('leaves a notice without Cancel open, and a key that is not Esc does nothing', async () => {
    const notice = themedConfirm('Close anyway?', { hideCancel: true, destructive: true, replacedAnswer: 'replaced' });
    const e = pressKey('Escape');
    expect(await answerSoon(notice)).toBe('open');
    expect(e.stopped).toBe(false);
    const question = themedConfirm('Start anyway?');
    expect(await notice).toBe('replaced');
    pressKey('Enter');
    expect(await answerSoon(question)).toBe('open');
    pressKey('Escape');
    expect(await answerSoon(question)).toBe(false);
  });

  it('does nothing once no box is open', () => {
    expect(isThemedConfirmOpen()).toBe(false);
    expect(pressKey('Escape').stopped).toBe(false);
  });
});

// Closing Studio asks about unsaved changes over whatever is up, an open question included.
describe('drawOverQuestion', () => {
  beforeAll(() => initThemedConfirm());
  const opened = () => Object.assign(fakeElement(), { style: { display: 'flex' } });
  const isOver = (dialog) => dialog.classList.contains('over-question');

  it('draws a dialog over the open question, and keeps Esc off the question meanwhile', () => {
    themedConfirm('Delete 3 takes?');
    const prompt = opened();
    drawOverQuestion(prompt);
    expect(isOver(prompt)).toBe(true);
    expect(pressKey('Escape').stopped).toBe(false);
    expect(isThemedConfirmOpen()).toBe(true);
    prompt.style.display = 'none';
    pressKey('Escape');
    expect(isThemedConfirmOpen()).toBe(false);
  });

  it('puts a question that opens later back on top, with its Esc', () => {
    themedConfirm('Delete 3 takes?');
    const prompt = opened();
    drawOverQuestion(prompt);
    themedConfirm('Save over it?');
    expect(isOver(prompt)).toBe(false);
    pressKey('Escape');
    expect(isThemedConfirmOpen()).toBe(false);
  });

  it('leaves a dialog where it is when no question is open', () => {
    const prompt = opened();
    drawOverQuestion(prompt);
    expect(isOver(prompt)).toBe(false);
  });
});

describe('a question another one takes the place of', () => {
  it('stays unanswered only when it gave no replacedAnswer', async () => {
    themedConfirm('Delete it?');
    expect(wouldStayUnanswered()).toBe(true);
    const asked = themedConfirm('Skip the copies?', { replacedAnswer: 'later' });
    expect(wouldStayUnanswered()).toBe(false);
    themedConfirm('Close Studio?');
    expect(await asked).toBe('later');
    dismissThemedConfirm(false);
    expect(wouldStayUnanswered()).toBe(false);
  });
});
