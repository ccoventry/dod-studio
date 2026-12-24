import { describe, it, expect, vi, afterEach } from 'vitest';

let closeHandler = null;
const destroy = vi.fn();
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ onCloseRequested: (cb) => { closeHandler = cb; }, destroy }),
}));
const batchPrompt = vi.hoisted(() => ({ confirmCloseDuringBatch: vi.fn(async () => true) }));
vi.mock('./batch_close_prompt.js', () => batchPrompt);
vi.mock('./capture_pane.js', () => ({ isCaptureRunning: () => false }));
vi.mock('./render_close_prompt.js', () => ({ confirmCloseDuringRenders: async () => true }));
vi.mock('./combine_clips.js', () => ({ isCombineRunning: () => false }));
vi.mock('./p47_close_prompt.js', () => ({ confirmCloseDuringP47: async () => true }));
// Counts setClosing(true) calls the way toast.js does, so the still-open
// timer's generation check runs as it would for real (#2012).
const closingFlag = vi.hoisted(() => {
  let generation = 0;
  return {
    setClosing: vi.fn((on) => { if (on) generation += 1; }),
    closingGeneration: () => generation,
    showToast: vi.fn(),
  };
});
vi.mock('./toast.js', () => closingFlag);

const { startCloseGuard } = await import('./close_guard.js');
const { batchSerial, bumpBatchSerial } = await import('./batch_serial.js');
const { STRINGS } = await import('./strings.js');

function guard(overrides = {}) {
  const app = {
    needsSavePrompt: () => true,
    requestUnsavedChangesConfirmation: vi.fn(async () => 'discard'),
    persistAppSettings: vi.fn(async () => {}),
    ...overrides,
  };
  vi.stubGlobal('window', { addEventListener: () => {} });
  startCloseGuard(app);
  return app;
}

describe('close guard (#1747)', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('asks the unsaved-changes prompt with the closing wording', async () => {
    const app = guard();
    await closeHandler({ preventDefault: () => {} });
    expect(app.requestUnsavedChangesConfirmation).toHaveBeenCalledWith({ closing: true });
  });

  it('stays open when the prompt is cancelled', async () => {
    destroy.mockClear();
    const app = guard({ requestUnsavedChangesConfirmation: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).not.toHaveBeenCalled();
    expect(app.persistAppSettings).not.toHaveBeenCalled();
  });

  it('asks nothing when there is nothing unsaved', async () => {
    const app = guard({ needsSavePrompt: () => false });
    await closeHandler({ preventDefault: () => {} });
    expect(app.requestUnsavedChangesConfirmation).not.toHaveBeenCalled();
  });

  it('names the running batch to the batch prompt by its serial (#1835)', async () => {
    guard();
    await closeHandler({ preventDefault: () => {} });
    const { batchId } = batchPrompt.confirmCloseDuringBatch.mock.calls.at(-1)[0];
    expect(batchId()).toBe(batchSerial());
    bumpBatchSerial();
    expect(batchId()).toBe(batchSerial());
  });

  it('marks Studio as closing before the shutdown work, so a teardown rejection shows no toast (#2012)', async () => {
    closingFlag.setClosing.mockClear();
    const app = guard({ persistAppSettings: vi.fn(async () => {
      expect(closingFlag.setClosing).toHaveBeenLastCalledWith(true);
    }) });
    await closeHandler({ preventDefault: () => {} });
    expect(app.persistAppSettings).toHaveBeenCalled();
    expect(closingFlag.setClosing).toHaveBeenLastCalledWith(true);
  });

  it('a close whose settings save fails clears the closing flag again and never destroys the window', async () => {
    closingFlag.setClosing.mockClear();
    guard({ persistAppSettings: vi.fn(async () => { throw new Error('disk full'); }) });
    destroy.mockClear();
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toThrow('disk full');
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [false]]);
    expect(destroy).not.toHaveBeenCalled();
  });

  it('a destroy that rejects keeps Studio marked as closing, so its error shows no toast (#2012)', async () => {
    vi.useFakeTimers();
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    destroy.mockRejectedValueOnce('failed to send message to the webview');
    guard();
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toBe('failed to send message to the webview');
    expect(closingFlag.setClosing.mock.calls).toEqual([[true]]);
    vi.advanceTimersByTime(9999);
    expect(closingFlag.setClosing.mock.calls).toEqual([[true]]);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
  });

  it('a window still open well after its destroy rejected clears the flag and shows the failure (#2012)', async () => {
    vi.useFakeTimers();
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    destroy.mockRejectedValueOnce(new Error('window gone wrong'));
    guard();
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toThrow('window gone wrong');
    vi.advanceTimersByTime(10000);
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [false]]);
    expect(closingFlag.showToast).toHaveBeenCalledWith(STRINGS.CLOSE_FAILED('window gone wrong'), 'error', 6000);
  });

  it('a second close cancels the first one\'s still-open check, so its own teardown shows no toast (#2012)', async () => {
    vi.useFakeTimers();
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    destroy.mockRejectedValueOnce('failed to send message to the webview');
    guard();
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toBe('failed to send message to the webview');
    vi.advanceTimersByTime(5000);
    destroy.mockResolvedValueOnce();
    await closeHandler({ preventDefault: () => {} });
    vi.advanceTimersByTime(10000);
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [true]]);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
  });

  it('a still-open check leaves the flag on when a restart has set it since (#2012)', async () => {
    vi.useFakeTimers();
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    destroy.mockRejectedValueOnce('failed to send message to the webview');
    guard();
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toBe('failed to send message to the webview');
    closingFlag.setClosing(true); // as Restart to Apply does in updater_pane.js
    vi.advanceTimersByTime(10000);
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [true]]);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
  });

  it('two overlapping closes whose destroys reject leave no timer to toast during a third close (#2012)', async () => {
    vi.useFakeTimers();
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    destroy.mockRejectedValueOnce('failed to send message to the webview');
    destroy.mockRejectedValueOnce('failed to send message to the webview');
    guard();
    const results = await Promise.allSettled([
      closeHandler({ preventDefault: () => {} }),
      closeHandler({ preventDefault: () => {} }),
    ]);
    expect(results.map((r) => r.status)).toEqual(['rejected', 'rejected']);
    destroy.mockResolvedValueOnce();
    await closeHandler({ preventDefault: () => {} });
    vi.advanceTimersByTime(20000);
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [true], [true]]);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
  });

  it('a cancelled close never marks Studio as closing', async () => {
    closingFlag.setClosing.mockClear();
    guard({ requestUnsavedChangesConfirmation: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(closingFlag.setClosing).not.toHaveBeenCalled();
  });
});
