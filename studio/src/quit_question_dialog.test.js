import { describe, it, expect, vi, beforeEach } from 'vitest';

// The question before Studio ends over the real themed dialog: there is one,
// and work that goes on under it can open its own.
vi.mock('./ipc_bridge.js', () => ({ getRenderJobs: vi.fn(async () => []), logFrontendEvent: vi.fn() }));

const elements = new Map();
function element() {
  const handlers = {};
  return {
    textContent: '', style: {}, classList: { toggle: () => {}, contains: () => false },
    addEventListener: (type, fn) => { handlers[type] = fn; },
    click: () => handlers.click?.(),
    after: () => {}, append: () => {}, replaceChildren: () => {}, focus: () => {}, contains: () => false,
  };
}
vi.stubGlobal('document', {
  querySelector: (selector) => {
    if (!selector.startsWith('#themed-confirm-')) return null;
    if (!elements.has(selector)) elements.set(selector, element());
    return elements.get(selector);
  },
  querySelectorAll: () => [],
  createElement: element,
});
vi.stubGlobal('window', { addEventListener: () => {}, removeEventListener: () => {} });

const { dismissThemedConfirm, initThemedConfirm, isThemedConfirmOpen, themedConfirm } = await import('./themed_confirm.js');
const { confirmInTurn } = await import('./themed_confirm_turn.js');
const { createMergedQuestion } = await import('./themed_confirm_merge.js');
const { confirmRunningWork, QUIT_WAY } = await import('./quit_question.js');
const { holdWork, isEnding, resetRunningWork } = await import('./running_work.js');
const { STRINGS } = await import('./strings.js');
initThemedConfirm();

const Q = STRINGS.QUIT;
const title = () => (isThemedConfirmOpen() ? elements.get('#themed-confirm-title').textContent : null);
const message = () => elements.get('#themed-confirm-message').textContent;
const press = (button) => elements.get(`#themed-confirm-${button}-btn`).click();
const close = (deps) => confirmRunningWork(QUIT_WAY.CLOSE, deps);

beforeEach(() => {
  resetRunningWork();
  dismissThemedConfirm(false);
});

describe('the question before Studio ends, over the real dialog', () => {
  it('answers itself no when work opens a question over it, and asks again at the next press', async () => {
    holdWork('findTidyTakes');
    const first = close();
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.stops));
    themedConfirm('Recycle 3 takes?', { title: 'Tidy up' });
    expect(await first).toBe(false);
    expect(isEnding()).toBe(false);
    expect(title()).toBe('Tidy up');
    const second = close();
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.stops));
    press('cancel');
    expect(await second).toBe(false);
  });

  it('answers a question no that would wait for good, and never one that asks again by itself', async () => {
    holdWork('split');
    const deleted = themedConfirm('Delete it?');
    const first = close();
    expect(await deleted).toBe(false);
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.stops));
    press('cancel');
    await first;

    const answered = vi.fn();
    confirmInTurn('Skip the copies?', { title: 'Copies' }).then(answered);
    await vi.waitFor(() => expect(title()).toBe('Copies'));
    const second = close();
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.stops));
    press('cancel');
    await second;
    expect(answered).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(title()).toBe('Copies'));
    press('ok');
    await vi.waitFor(() => expect(answered).toHaveBeenCalledWith(true));
  });

  it('a question opened over the wait does not keep Studio open for good', async () => {
    const end = holdWork('rename');
    // The offer to go anyway comes when the test says so.
    let slow;
    const wait = (ms) => new Promise((resolve) => { if (ms === 1000) slow = resolve; else setTimeout(resolve, 0); });
    const done = close({ goAnywayAfterMs: 1000, wait });
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.finishes));
    press('ok');
    await vi.waitFor(() => expect(message()).toBe(Q.WAYS.close.WAITING));
    const over = themedConfirm('Try again?', { title: 'Rename' });
    slow();
    expect(await over).toBe(false);
    await vi.waitFor(() => expect(message()).toBe(Q.SLOW));
    end();
    expect(await done).toBe(true);
    expect(isThemedConfirmOpen()).toBe(false);
  });

  it('a question opened over the offer to go anyway keeps Studio open', async () => {
    const end = holdWork('rename');
    let slow;
    const wait = (ms) => new Promise((resolve) => { if (ms === 1000) slow = resolve; else setTimeout(resolve, 0); });
    const done = close({ goAnywayAfterMs: 1000, wait });
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.finishes));
    press('ok');
    await vi.waitFor(() => expect(message()).toBe(Q.WAYS.close.WAITING));
    slow();
    await vi.waitFor(() => expect(message()).toBe(Q.SLOW));
    themedConfirm('Try again?', { title: 'Rename' });
    expect(await done).toBe(false);
    expect(isEnding()).toBe(false);
    end();
  });

  it('brings back a question asked in turn when the user went ahead and then stayed open', async () => {
    const end = holdWork('rename');
    const answered = vi.fn();
    confirmInTurn('Bring in the saved marks?', { title: 'Saved marks' }).then(answered);
    await vi.waitFor(() => expect(title()).toBe('Saved marks'));
    let slow;
    const wait = (ms) => new Promise((resolve) => { if (ms === 1000) slow = resolve; else setTimeout(resolve, 0); });
    const done = close({ goAnywayAfterMs: 1000, wait });
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.finishes));
    press('ok');
    await vi.waitFor(() => expect(message()).toBe(Q.WAYS.close.WAITING));
    // Longer than its look for a free screen: it must neither open nor give up.
    await new Promise((resolve) => { setTimeout(resolve, 700); });
    slow();
    await vi.waitFor(() => expect(message()).toBe(Q.SLOW));
    press('cancel');
    expect(await done).toBe(false);
    expect(answered).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(title()).toBe('Saved marks'));
    press('cancel');
    end();
  });

  // A queue Split moves the demo's marks onto its pieces only once its scan
  // has asked about identical copies.
  it.each([['open before', true], ['asked during the wait', false]])('does not hold up a Split whose copies question is %s', async (_, before) => {
    const onAnswer = vi.fn();
    const add = createMergedQuestion({ name: 'Copies', ask: (items, replacedAnswer) => themedConfirm('Switch?', { title: 'Copies', replacedAnswer }), onAnswer });
    const end = holdWork('split');
    const marksMoved = vi.fn();
    const split = () => add(['a.dem']).then((answer) => { marksMoved(answer); end(); });
    if (before) split();
    if (before) await vi.waitFor(() => expect(title()).toBe('Copies'));
    const offered = vi.fn();
    const done = close({ log: offered });
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.stops));
    press('ok');
    await vi.waitFor(() => expect(message()).toBe(Q.WAYS.close.WAITING));
    if (!before) split();
    expect(await done).toBe(true);
    expect(marksMoved).toHaveBeenCalledWith(null);
    expect(onAnswer).not.toHaveBeenCalled();
    expect(isThemedConfirmOpen()).toBe(false);
  });
});
