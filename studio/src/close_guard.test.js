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

const { startCloseGuard, confirmUnsavedBeforeQuit } = await import('./close_guard.js');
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
});

describe('the unsaved-project check before an update ends Studio (#2206)', () => {
  const project = (unsaved, answer) => ({
    needsSavePrompt: () => unsaved,
    requestUnsavedChangesConfirmation: vi.fn(async () => answer),
  });

  it('goes straight on without asking when the project has nothing unsaved', async () => {
    const app = project(false, false);
    expect(await confirmUnsavedBeforeQuit(app)).toBe(true);
    expect(app.requestUnsavedChangesConfirmation).not.toHaveBeenCalled();
  });

  it('asks with the closing wording when the project has unsaved changes', async () => {
    const app = project(true, 'save');
    await confirmUnsavedBeforeQuit(app);
    expect(app.requestUnsavedChangesConfirmation).toHaveBeenCalledWith({ closing: true });
  });

  it('stops when the prompt is cancelled', async () => {
    expect(await confirmUnsavedBeforeQuit(project(true, false))).toBe(false);
  });

  it('goes on after Save', async () => {
    expect(await confirmUnsavedBeforeQuit(project(true, 'save'))).toBe(true);
  });

  it('goes on after Don\'t Save', async () => {
    expect(await confirmUnsavedBeforeQuit(project(true, 'discard'))).toBe(true);
  });
});
