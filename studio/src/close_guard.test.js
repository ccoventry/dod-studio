import { describe, it, expect, vi, afterEach } from 'vitest';

let closeHandler = null;
const destroy = vi.fn();
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ onCloseRequested: (cb) => { closeHandler = cb; }, destroy }),
}));
const batchPrompt = vi.hoisted(() => ({ confirmCloseDuringBatch: vi.fn(async () => true) }));
vi.mock('./batch_close_prompt.js', () => batchPrompt);
const isCaptureCancelled = vi.hoisted(() => () => false);
vi.mock('./capture_pane.js', () => ({ isCaptureRunning: () => false, isCaptureCancelled }));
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
const ipc = vi.hoisted(() => ({ logFrontendEvent: vi.fn(), drainFrontendLog: vi.fn(async () => {}), stopTakingOpenFiles: vi.fn(async () => {}), takeOpenFilesAgain: vi.fn(async () => {}) }));
vi.mock('./ipc_bridge.js', () => ipc);
const marks = vi.hoisted(() => ({ projectLeft: vi.fn(async () => {}) }));
vi.mock('./batch_marks.js', () => marks);

const { startCloseGuard } = await import('./close_guard.js');
const { batchSerial, bumpBatchSerial } = await import('./batch_serial.js');
const { STRINGS } = await import('./strings.js');

function guard(overrides = {}) {
  const app = {
    needsSavePrompt: () => true,
    requestUnsavedChangesConfirmation: vi.fn(async () => 'discard'),
    flushReviewLibrary: vi.fn(async () => {}),
    persistAppSettings: vi.fn(async () => ({ failed: false })),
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

  it("gives up a batch's unsaved marks only as Studio goes, and waits for that", async () => {
    marks.projectLeft.mockClear();
    destroy.mockClear();
    guard({ requestUnsavedChangesConfirmation: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    let fail = true;
    guard({ persistAppSettings: vi.fn(async () => ({ failed: fail, error: 'disk full' })) });
    await closeHandler({ preventDefault: () => {} });
    expect(marks.projectLeft).not.toHaveBeenCalled();

    fail = false;
    marks.projectLeft.mockImplementationOnce(async () => { expect(destroy).not.toHaveBeenCalled(); });
    await closeHandler({ preventDefault: () => {} });
    expect(marks.projectLeft).toHaveBeenCalledTimes(1);
    expect(destroy).toHaveBeenCalledTimes(1);
  });

  it('stops taking files from Explorer once closing is decided, before saving (#2080)', async () => {
    ipc.stopTakingOpenFiles.mockClear();
    const order = [];
    ipc.stopTakingOpenFiles.mockImplementationOnce(async () => { order.push('stop'); });
    const app = guard({ persistAppSettings: vi.fn(async () => { order.push('save'); }) });
    await closeHandler({ preventDefault: () => {} });
    expect(order).toEqual(['stop', 'save']);
    expect(app.persistAppSettings).toHaveBeenCalled();
  });

  it('keeps taking files from Explorer when the close is cancelled (#2080)', async () => {
    ipc.stopTakingOpenFiles.mockClear();
    guard({ requestUnsavedChangesConfirmation: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(ipc.stopTakingOpenFiles).not.toHaveBeenCalled();
  });

  it('takes files from Explorer again when a failed settings save keeps Studio open (#2080, #2012)', async () => {
    ipc.takeOpenFilesAgain.mockClear();
    let fail = true;
    guard({ persistAppSettings: vi.fn(async () => ({ failed: fail, error: 'disk full' })) });
    await closeHandler({ preventDefault: () => {} });
    expect(ipc.takeOpenFilesAgain).toHaveBeenCalledTimes(1);
    fail = false;
    await closeHandler({ preventDefault: () => {} });
    expect(ipc.takeOpenFilesAgain).toHaveBeenCalledTimes(1);
  });

  it('takes files from Explorer again when the question about unsaved Review marks keeps Studio open (#2080, #2439)', async () => {
    ipc.takeOpenFilesAgain.mockClear();
    guard({ flushReviewLibrary: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(ipc.takeOpenFilesAgain).toHaveBeenCalledTimes(1);
  });

  it('takes files from Explorer again when the window is still there well after its destroy rejected (#2080, #2012)', async () => {
    vi.useFakeTimers();
    ipc.takeOpenFilesAgain.mockClear();
    destroy.mockRejectedValueOnce(new Error('window gone wrong'));
    guard();
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toThrow('window gone wrong');
    vi.advanceTimersByTime(9999);
    expect(ipc.takeOpenFilesAgain).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(ipc.takeOpenFilesAgain).toHaveBeenCalledTimes(1);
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

  it('tells the batch prompt whether Cancel Batch was pressed', async () => {
    guard();
    await closeHandler({ preventDefault: () => {} });
    expect(batchPrompt.confirmCloseDuringBatch.mock.calls.at(-1)[0].isCancelled).toBe(isCaptureCancelled);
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

  it('refuses to start without the review-library flush or the settings save, so a missing wire is loud (#2012)', () => {
    vi.stubGlobal('window', { addEventListener: () => {} });
    const base = { needsSavePrompt: () => false, requestUnsavedChangesConfirmation: async () => 'discard' };
    expect(() => startCloseGuard({ ...base, persistAppSettings: async () => ({}) })).toThrow(/flushReviewLibrary/);
    expect(() => startCloseGuard({ ...base, flushReviewLibrary: async () => {} })).toThrow(/persistAppSettings/);
  });

  it('writes the review marks after marking Studio as closing and before the settings save (#2012)', async () => {
    closingFlag.setClosing.mockClear();
    const order = [];
    guard({
      flushReviewLibrary: vi.fn(async () => { order.push(['flush', closingFlag.setClosing.mock.calls.length]); }),
      persistAppSettings: vi.fn(async () => { order.push(['save']); return { failed: false }; }),
    });
    await closeHandler({ preventDefault: () => {} });
    expect(order).toEqual([['flush', 1], ['save']]);
  });

  it('a review-library flush that rejects still saves the settings and closes, and logs it (#2012)', async () => {
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    ipc.logFrontendEvent.mockClear();
    const err = new Error('review library write failed');
    const app = guard({ flushReviewLibrary: vi.fn(async () => { throw err; }) });
    destroy.mockClear();
    await expect(closeHandler({ preventDefault: () => {} })).resolves.toBeUndefined();
    expect(app.persistAppSettings).toHaveBeenCalledTimes(1);
    expect(destroy).toHaveBeenCalledTimes(1);
    // Still closing: the flag is only cleared by a failed save or the
    // still-open timer, and no toast blames the settings.
    expect(closingFlag.setClosing.mock.calls).toEqual([[true]]);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.CLOSE_REVIEW_FLUSH_FAILED_LOG('review library write failed', err.stack));
  });

  it('a flush answered Keep Studio open saves no settings, keeps the window and clears the closing flag (#2439)', async () => {
    closingFlag.setClosing.mockClear();
    destroy.mockClear();
    const app = guard({ flushReviewLibrary: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(app.persistAppSettings).not.toHaveBeenCalled();
    expect(destroy).not.toHaveBeenCalled();
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [false]]);
  });

  it('two closes whose settings save fails leave a message the next close takes down (#2439)', async () => {
    const toast = { remove: vi.fn() };
    closingFlag.showToast.mockReturnValueOnce(toast); // the second is the same text: nothing new is shown
    guard({ persistAppSettings: vi.fn(async () => ({ failed: true, error: 'locked' })) });
    await Promise.all([closeHandler({ preventDefault: () => {} }), closeHandler({ preventDefault: () => {} })]);
    expect(closingFlag.showToast).toHaveReturnedWith(toast);
    toast.remove.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(toast.remove).toHaveBeenCalledTimes(1);
  });

  it('after a close answered Keep Studio open, a failed settings save is said again before one quits (#2439)', async () => {
    destroy.mockClear();
    const flushReviewLibrary = vi.fn(async () => true);
    guard({ flushReviewLibrary, persistAppSettings: vi.fn(async () => ({ failed: true, error: 'locked' })) });
    await closeHandler({ preventDefault: () => {} }); // says the settings aren't saved
    flushReviewLibrary.mockResolvedValueOnce(false);
    await closeHandler({ preventDefault: () => {} }); // Keep Studio open
    closingFlag.showToast.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(closingFlag.showToast).toHaveBeenCalledTimes(1);
    expect(destroy).not.toHaveBeenCalled();
  });

  it("the settings save's own answer reaches the guard, so a failed save keeps Studio open (#2012)", async () => {
    // As main.js passes it: the function itself, not a wrapper that could
    // drop its { failed } answer.
    const persistAppSettings = vi.fn(async () => ({ failed: true, error: 'The game folder is empty' }));
    closingFlag.showToast.mockClear();
    guard({ persistAppSettings });
    destroy.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(persistAppSettings).toHaveBeenCalledTimes(1);
    expect(destroy).not.toHaveBeenCalled();
    expect(closingFlag.showToast.mock.calls.at(-1)[0]).toBe(
      STRINGS.CLOSE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed('The game folder is empty')),
    );
  });

  it('a close whose settings save throws keeps Studio open, says why and logs the error with its stack (#2012)', async () => {
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    ipc.logFrontendEvent.mockClear();
    const err = new Error('disk full');
    guard({ persistAppSettings: vi.fn(async () => { throw err; }) });
    destroy.mockClear();
    await expect(closeHandler({ preventDefault: () => {} })).resolves.toBeUndefined();
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [false]]);
    expect(destroy).not.toHaveBeenCalled();
    expect(closingFlag.showToast).toHaveBeenCalledTimes(1);
    expect(closingFlag.showToast).toHaveBeenCalledWith(
      STRINGS.CLOSE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed('disk full')),
      'error',
      0,
      { sticky: true },
    );
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.CLOSE_SETTINGS_SAVE_THREW_LOG('disk full', err.stack));
  });

  it('a close whose settings save fails keeps Studio open and says why (#2012)', async () => {
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    guard({ persistAppSettings: vi.fn(async () => ({ failed: true, error: 'Access is denied. (os error 5)' })) });
    destroy.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).not.toHaveBeenCalled();
    expect(closingFlag.setClosing.mock.calls).toEqual([[true], [false]]);
    expect(closingFlag.showToast).toHaveBeenCalledWith(
      STRINGS.CLOSE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed('Access is denied. (os error 5)')),
      'error',
      0,
      { sticky: true },
    );
  });

  it('the next close takes the sticky stay-open toast down before it saves again (#2012)', async () => {
    const toast = { remove: vi.fn() };
    closingFlag.showToast.mockReturnValueOnce(toast);
    let fail = true;
    guard({ persistAppSettings: vi.fn(async () => {
      if (!fail) expect(toast.remove).toHaveBeenCalledTimes(1);
      return { failed: fail, error: 'disk full' };
    }) });
    await closeHandler({ preventDefault: () => {} });
    expect(toast.remove).not.toHaveBeenCalled();
    fail = false;
    await closeHandler({ preventDefault: () => {} });
    expect(toast.remove).toHaveBeenCalledTimes(1);
  });

  it('the close after a failed save quits even if that save fails too, and logs it (#2012)', async () => {
    const persistAppSettings = vi.fn(async () => ({ failed: true, error: 'Access is denied. (os error 5)' }));
    guard({ persistAppSettings });
    await closeHandler({ preventDefault: () => {} });
    destroy.mockClear();
    closingFlag.setClosing.mockClear();
    closingFlag.showToast.mockClear();
    ipc.logFrontendEvent.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).toHaveBeenCalledTimes(1);
    expect(closingFlag.setClosing.mock.calls).toEqual([[true]]);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.CLOSE_SETTINGS_NOT_SAVED_QUIT_LOG('Access is denied. (os error 5)'));
  });

  it("destroys the window only once the close's log lines are written, so the quit line reaches the activity log (#2012)", async () => {
    const persistAppSettings = vi.fn(async () => ({ failed: true, error: 'Access is denied. (os error 5)' }));
    guard({ persistAppSettings });
    await closeHandler({ preventDefault: () => {} });
    destroy.mockClear();
    ipc.logFrontendEvent.mockClear();
    const order = [];
    ipc.logFrontendEvent.mockImplementationOnce(() => { order.push('quit line'); });
    let drained;
    ipc.drainFrontendLog.mockImplementationOnce(() => {
      order.push('drain');
      return new Promise((resolve) => { drained = resolve; });
    });
    const closing = closeHandler({ preventDefault: () => {} });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(order).toEqual(['quit line', 'drain']);
    expect(destroy).not.toHaveBeenCalled();
    drained();
    await closing;
    expect(destroy).toHaveBeenCalledTimes(1);
  });

  it('the close after a save that threw quits even if its save throws too (#2012)', async () => {
    closingFlag.showToast.mockClear();
    guard({ persistAppSettings: vi.fn(async () => { throw new Error('bad field'); }) });
    destroy.mockClear();
    await expect(closeHandler({ preventDefault: () => {} })).resolves.toBeUndefined();
    expect(destroy).not.toHaveBeenCalled();
    expect(closingFlag.showToast).toHaveBeenCalledWith(
      STRINGS.CLOSE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed('bad field')),
      'error',
      0,
      { sticky: true },
    );
    closingFlag.showToast.mockClear();
    ipc.logFrontendEvent.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).toHaveBeenCalledTimes(1);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.CLOSE_SETTINGS_NOT_SAVED_QUIT_LOG('bad field'));
  });

  it('a close whose save works after a failed one still keeps Studio open the next time its save fails (#2012)', async () => {
    let fail = true;
    guard({ persistAppSettings: vi.fn(async () => ({ failed: fail, error: 'disk full' })) });
    await closeHandler({ preventDefault: () => {} });
    fail = false;
    await closeHandler({ preventDefault: () => {} });
    fail = true;
    destroy.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).not.toHaveBeenCalled();
  });

  it('a close that went on unsaved and whose window stayed quits at the next close too (#2206)', async () => {
    vi.useFakeTimers();
    guard({ persistAppSettings: vi.fn(async () => ({ failed: true, error: 'disk full' })) });
    destroy.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).not.toHaveBeenCalled();
    destroy.mockRejectedValueOnce(new Error('window gone wrong'));
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toThrow('window gone wrong');
    vi.advanceTimersByTime(10000);
    destroy.mockClear();
    closingFlag.showToast.mockClear();
    await closeHandler({ preventDefault: () => {} });
    expect(destroy).toHaveBeenCalledTimes(1);
    expect(closingFlag.showToast).not.toHaveBeenCalled();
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
