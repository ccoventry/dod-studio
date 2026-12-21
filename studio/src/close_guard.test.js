import { describe, it, expect, vi } from 'vitest';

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
const errorReporter = vi.hoisted(() => ({ setClosing: vi.fn() }));
vi.mock('./error_reporter.js', () => errorReporter);

const { startCloseGuard } = await import('./close_guard.js');
const { batchSerial, bumpBatchSerial } = await import('./batch_serial.js');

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

  it('tells the error reporter Studio is closing before the shutdown work, so a teardown rejection shows no toast (#2012)', async () => {
    errorReporter.setClosing.mockClear();
    const app = guard({ persistAppSettings: vi.fn(async () => {
      expect(errorReporter.setClosing).toHaveBeenLastCalledWith(true);
    }) });
    await closeHandler({ preventDefault: () => {} });
    expect(app.persistAppSettings).toHaveBeenCalled();
    expect(errorReporter.setClosing).toHaveBeenLastCalledWith(true);
  });

  it('a close whose shutdown work fails clears the closing flag again', async () => {
    errorReporter.setClosing.mockClear();
    guard({ persistAppSettings: vi.fn(async () => { throw new Error('disk full'); }) });
    await expect(closeHandler({ preventDefault: () => {} })).rejects.toThrow('disk full');
    expect(errorReporter.setClosing.mock.calls).toEqual([[true], [false]]);
  });

  it('a cancelled close never marks Studio as closing', async () => {
    errorReporter.setClosing.mockClear();
    guard({ requestUnsavedChangesConfirmation: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(errorReporter.setClosing).not.toHaveBeenCalled();
  });
});
