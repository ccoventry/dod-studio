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
const bridge = vi.hoisted(() => ({ stopTakingOpenFiles: vi.fn(async () => {}) }));
vi.mock('./ipc_bridge.js', () => bridge);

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

  it('stops taking files from Explorer once closing is decided, before saving (#2080)', async () => {
    bridge.stopTakingOpenFiles.mockClear();
    const order = [];
    bridge.stopTakingOpenFiles.mockImplementationOnce(async () => { order.push('stop'); });
    const app = guard({ persistAppSettings: vi.fn(async () => { order.push('save'); }) });
    await closeHandler({ preventDefault: () => {} });
    expect(order).toEqual(['stop', 'save']);
    expect(app.persistAppSettings).toHaveBeenCalled();
  });

  it('keeps taking files from Explorer when the close is cancelled (#2080)', async () => {
    bridge.stopTakingOpenFiles.mockClear();
    guard({ requestUnsavedChangesConfirmation: vi.fn(async () => false) });
    await closeHandler({ preventDefault: () => {} });
    expect(bridge.stopTakingOpenFiles).not.toHaveBeenCalled();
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
});
