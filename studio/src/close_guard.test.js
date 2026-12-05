import { describe, it, expect, vi } from 'vitest';

let closeHandler = null;
const destroy = vi.fn();
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ onCloseRequested: (cb) => { closeHandler = cb; }, destroy }),
}));
vi.mock('./batch_close_prompt.js', () => ({ confirmCloseDuringBatch: async () => true }));
vi.mock('./capture_pane.js', () => ({ isCaptureRunning: () => false }));
vi.mock('./render_close_prompt.js', () => ({ confirmCloseDuringRenders: async () => true }));
vi.mock('./combine_clips.js', () => ({ isCombineRunning: () => false }));
vi.mock('./p47_close_prompt.js', () => ({ confirmCloseDuringP47: async () => true }));

const { startCloseGuard } = await import('./close_guard.js');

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
});
