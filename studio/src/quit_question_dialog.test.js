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
const { confirmRunningWork, isAskingAboutWork, QUIT_WAY } = await import('./quit_question.js');
const { holdWork, isEnding, resetRunningWork } = await import('./running_work.js');
const { STRINGS } = await import('./strings.js');
initThemedConfirm();

const Q = STRINGS.QUIT;
const title = () => (isThemedConfirmOpen() ? elements.get('#themed-confirm-title').textContent : null);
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
    expect(isAskingAboutWork()).toBe(false);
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
    const done = close({ goAnywayAfterMs: 300 });
    await vi.waitFor(() => expect(title()).toBe(Q.TITLE.finishes));
    press('ok');
    await vi.waitFor(() => expect(title()).toBe(Q.WAITING_TITLE));
    const over = themedConfirm('Try again?', { title: 'Rename' });
    expect(await over).toBe(false);
    await vi.waitFor(() => expect(elements.get('#themed-confirm-message').textContent).toBe(Q.SLOW));
    end();
    expect(await done).toBe(true);
    expect(isThemedConfirmOpen()).toBe(false);
  });
});
