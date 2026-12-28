import { describe, it, expect, vi, beforeEach } from 'vitest';

// close_guard.js's prepareToQuit: what the window close and the updater's
// Restart to Apply and Download & Install all run before Studio ends (#2206).
const order = vi.hoisted(() => []);
const prompts = vi.hoisted(() => ({
  renders: vi.fn(async () => { order.push('renders'); return true; }),
  p47: vi.fn(async () => { order.push('p47'); return true; }),
}));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onCloseRequested: () => {}, destroy: vi.fn() }) }));
vi.mock('./batch_close_prompt.js', () => ({ confirmCloseDuringBatch: async () => true }));
vi.mock('./capture_pane.js', () => ({ isCaptureRunning: () => false }));
vi.mock('./render_close_prompt.js', () => ({ confirmCloseDuringRenders: prompts.renders }));
vi.mock('./combine_clips.js', () => ({ isCombineRunning: () => false }));
vi.mock('./p47_close_prompt.js', () => ({ confirmCloseDuringP47: prompts.p47 }));
const toast = vi.hoisted(() => ({ setClosing: vi.fn(), closingGeneration: () => 0, showToast: vi.fn() }));
vi.mock('./toast.js', () => toast);
const ipc = vi.hoisted(() => ({ logFrontendEvent: vi.fn(), drainFrontendLog: vi.fn(async () => {}) }));
vi.mock('./ipc_bridge.js', () => ipc);

const { prepareToQuit } = await import('./close_guard.js');
const { STRINGS } = await import('./strings.js');

/** A project with or without unsaved changes, whose prompt answers `answer`. */
function project(unsaved, answer = 'discard') {
  return {
    needsSavePrompt: () => unsaved,
    requestUnsavedChangesConfirmation: vi.fn(async () => { order.push('unsaved'); return answer; }),
    flushReviewLibrary: vi.fn(async () => { order.push('marks'); }),
    persistAppSettings: vi.fn(async () => { order.push('save'); return { failed: false }; }),
  };
}

beforeEach(() => {
  order.length = 0;
  prompts.renders.mockClear();
  prompts.p47.mockClear();
});

describe('the steps before Studio ends (#2206)', () => {
  it('asks about renders, then a protocol-47 convert, then the unsaved project, then saves the review marks and the settings', async () => {
    expect(await prepareToQuit(project(true, 'save'))).toBe(true);
    expect(order).toEqual(['renders', 'p47', 'unsaved', 'marks', 'save']);
  });

  it('goes straight on to the save when the project has nothing unsaved', async () => {
    const app = project(false);
    expect(await prepareToQuit(app)).toBe(true);
    expect(app.requestUnsavedChangesConfirmation).not.toHaveBeenCalled();
    expect(app.persistAppSettings).toHaveBeenCalledTimes(1);
  });

  it('leaves the closing flag alone, since the updater downloads after it with Studio open (#2012)', async () => {
    toast.setClosing.mockClear();
    await prepareToQuit(project(true));
    expect(toast.setClosing).not.toHaveBeenCalled();
  });

  it('a review-library flush that rejects is logged and still saves the settings (#2012)', async () => {
    const err = new Error('review library write failed');
    const app = { ...project(false), flushReviewLibrary: async () => { throw err; } };
    expect(await prepareToQuit(app)).toBe(true);
    expect(app.persistAppSettings).toHaveBeenCalledTimes(1);
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.CLOSE_REVIEW_FLUSH_FAILED_LOG('review library write failed', err.stack));
  });

  it('asks the unsaved prompt with the closing wording', async () => {
    const app = project(true);
    await prepareToQuit(app);
    expect(app.requestUnsavedChangesConfirmation).toHaveBeenCalledWith({ closing: true });
  });

  it("goes on after Save and after Don't Save", async () => {
    expect(await prepareToQuit(project(true, 'save'))).toBe(true);
    expect(await prepareToQuit(project(true, 'discard'))).toBe(true);
  });

  it('stops on Cancel, before the review library and settings are saved', async () => {
    const app = project(true, false);
    expect(await prepareToQuit(app)).toBe(false);
    expect(app.flushReviewLibrary).not.toHaveBeenCalled();
    expect(app.persistAppSettings).not.toHaveBeenCalled();
  });

  it('stops when the renders prompt is answered no, asking nothing more', async () => {
    prompts.renders.mockResolvedValueOnce(false);
    const app = project(true);
    expect(await prepareToQuit(app)).toBe(false);
    expect(prompts.p47).not.toHaveBeenCalled();
    expect(app.requestUnsavedChangesConfirmation).not.toHaveBeenCalled();
    expect(app.persistAppSettings).not.toHaveBeenCalled();
  });

  it('stops when the protocol-47 prompt is answered no', async () => {
    prompts.p47.mockResolvedValueOnce(false);
    const app = project(true);
    expect(await prepareToQuit(app)).toBe(false);
    expect(app.requestUnsavedChangesConfirmation).not.toHaveBeenCalled();
    expect(app.persistAppSettings).not.toHaveBeenCalled();
  });
});
