import { describe, it, expect, vi, beforeEach } from 'vitest';

// The question before tracked demos leave the queue (Clear All, Clear
// Selected, a tracked row's Remove): it takes the keyboard while it is open,
// and every way of asking gets one answer.
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./take_index.js', () => ({ isDemoTracked: () => true }));
vi.mock('./master_pane.js', () => ({ getCheckedDemoPaths: () => [], setCheckedDemoPaths: vi.fn(), getVisibleDemos: () => [] }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./dialog_focus.js', () => ({ takeDialogFocus: vi.fn(), returnDialogFocus: vi.fn() }));

const elements = {};
function element() {
  const el = { style: { display: 'none' }, textContent: '', addEventListener: (_, fn) => { el.click = fn; } };
  return el;
}
for (const id of ['modal', 'title', 'summary', 'target', 'confirm-btn', 'cancel-btn', 'save-first-btn']) {
  elements[`#clear-all-${id}`] = element();
}
globalThis.document = { querySelector: (sel) => elements[sel] ?? null };

const { createQueueActions } = await import('./queue_actions.js');
const { takeDialogFocus, returnDialogFocus } = await import('./dialog_focus.js');
const saveProjectSession = vi.fn();
const { requestTrackedClearConfirmation } = createQueueActions({
  getDemos: () => [], replaceDemos: vi.fn(), saveProjectSession, saveTargetLine: () => '',
});
const modal = elements['#clear-all-modal'];
const ask = () => requestTrackedClearConfirmation([{ path: 'C:/demos/a.dem', streaks: [] }], { title: 'Remove', verb: 'removes' });

beforeEach(() => vi.clearAllMocks());

describe('the question before tracked demos are removed', () => {
  it.each([['cancel-btn', false], ['confirm-btn', 'confirm']])('takes the keyboard, and %s closes it, gives the keyboard back and answers', async (button, answer) => {
    const asked = ask();
    expect(modal.style.display).toBe('flex');
    expect(takeDialogFocus).toHaveBeenCalledWith(modal);
    expect(returnDialogFocus).not.toHaveBeenCalled();
    elements[`#clear-all-${button}`].click();
    expect(modal.style.display).toBe('none');
    expect(returnDialogFocus).toHaveBeenCalledWith(modal);
    expect(await asked).toBe(answer);
  });

  it('stays open and keeps the keyboard when Save Session First saved nothing', async () => {
    saveProjectSession.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    const asked = ask();
    await elements['#clear-all-save-first-btn'].click();
    expect(modal.style.display).toBe('flex');
    expect(returnDialogFocus).not.toHaveBeenCalled();
    await elements['#clear-all-save-first-btn'].click();
    expect(returnDialogFocus).toHaveBeenCalledTimes(1);
    expect(await asked).toBe('save-first');
  });

  it('does not answer the next question when a save ends after its own was cancelled', async () => {
    let saved;
    saveProjectSession.mockReturnValueOnce(new Promise((resolve) => { saved = resolve; }));
    const first = ask();
    const saving = elements['#clear-all-save-first-btn'].click();
    elements['#clear-all-cancel-btn'].click();
    expect(await first).toBe(false);
    const second = ask();
    saved(true);
    await saving;
    expect(modal.style.display).toBe('flex');
    elements['#clear-all-cancel-btn'].click();
    expect(await second).toBe(false);
  });

  it('answers No to a question that another one replaces', async () => {
    const first = ask();
    const second = ask();
    expect(await first).toBe(false);
    elements['#clear-all-confirm-btn'].click();
    expect(await second).toBe('confirm');
  });
});
