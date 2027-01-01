import { describe, it, expect, vi, beforeEach } from 'vitest';

// close_guard.js's prepareToQuit: what the updater's Restart to Apply and
// Download & Install run before Studio ends (#2206). The window close asks the
// same questions, then saves on its own (close_guard.test.js).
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

const { createPrepareToQuit } = await import('./close_guard.js');
const { STRINGS } = await import('./strings.js');

/** One press of an update button in a Studio just started. */
const prepareToQuit = (app) => createPrepareToQuit(app)();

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
  toast.showToast.mockClear();
  ipc.logFrontendEvent.mockClear();
  ipc.drainFrontendLog.mockClear();
});

describe('the steps before Studio ends (#2206)', () => {
  it('asks about renders, then a protocol-47 convert, then the unsaved project, then saves the review marks and the settings', async () => {
    expect(await prepareToQuit(project(true, 'save'))).toBe(true);
    expect(order).toEqual(['renders', 'p47', 'unsaved', 'marks', 'save']);
    expect(prompts.renders).toHaveBeenCalledWith(expect.objectContaining({ forUpdate: true }));
  });

  it('goes straight on to the save when the project has nothing unsaved', async () => {
    const app = project(false);
    expect(await prepareToQuit(app)).toBe(true);
    expect(app.requestUnsavedChangesConfirmation).not.toHaveBeenCalled();
    expect(app.persistAppSettings).toHaveBeenCalledTimes(1);
  });

  it('leaves the closing flag to the updater, which sets it as it restarts or installs (#2012)', async () => {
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

  it('waits for the queued log lines before it says go, so the end drops none (#2012)', async () => {
    let drained;
    ipc.drainFrontendLog.mockImplementationOnce(() => {
      order.push('drain');
      return new Promise((resolve) => { drained = resolve; });
    });
    let answer;
    const quitting = prepareToQuit(project(false)).then((go) => { answer = go; });
    await vi.waitFor(() => expect(order).toEqual(['renders', 'p47', 'marks', 'save', 'drain']));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(answer).toBeUndefined();
    drained();
    await quitting;
    expect(answer).toBe(true);
  });
});

describe('review marks that cannot be saved before an update ends Studio (#2439)', () => {
  it('stops when the user keeps Studio open, without trying the settings or asking Studio to end', async () => {
    const app = { ...project(false), flushReviewLibrary: async () => false };
    expect(await prepareToQuit(app)).toBe(false);
    expect(app.persistAppSettings).not.toHaveBeenCalled();
    expect(ipc.drainFrontendLog).not.toHaveBeenCalled();
    expect(toast.showToast).not.toHaveBeenCalled();
  });

  it('a settings save that fails after that stops once more, though it had stopped a press before', async () => {
    const app = { ...project(false), persistAppSettings: async () => ({ failed: true, error: 'disk full' }) };
    app.flushReviewLibrary = vi.fn(async () => true);
    const press = createPrepareToQuit(app);
    expect(await press()).toBe(false);
    app.flushReviewLibrary.mockResolvedValueOnce(false);
    expect(await press()).toBe(false);
    expect(await press()).toBe(false);
    expect(await press()).toBe(true);
    expect(toast.showToast).toHaveBeenCalledTimes(2);
  });
});

describe('a settings save that fails before an update ends Studio (#2206, #2012)', () => {
  const notSaved = (reason) => [
    STRINGS.UPDATE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed(reason)), 'error', 0, { sticky: true },
  ];

  it('stops once and says so, then goes on', async () => {
    const press = createPrepareToQuit({ ...project(false), persistAppSettings: async () => ({ failed: true, error: 'disk full' }) });
    expect(await press()).toBe(false);
    expect(toast.showToast.mock.calls).toEqual([notSaved('disk full')]);
    toast.showToast.mockClear();
    expect(await press()).toBe(true);
    expect(toast.showToast).not.toHaveBeenCalled();
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.UPDATE_SETTINGS_NOT_SAVED_LOG('disk full'));
  });

  it('goes on at every press after the one it stopped', async () => {
    const press = createPrepareToQuit({ ...project(false), persistAppSettings: async () => ({ failed: true, error: 'disk full' }) });
    expect(await press()).toBe(false);
    expect(await press()).toBe(true);
    expect(await press()).toBe(true);
  });

  it('that throws counts as failed, and its stack is logged', async () => {
    const err = new Error('bad field');
    const press = createPrepareToQuit({ ...project(false), persistAppSettings: async () => { throw err; } });
    expect(await press()).toBe(false);
    expect(toast.showToast.mock.calls).toEqual([notSaved('bad field')]);
    expect(ipc.logFrontendEvent).toHaveBeenCalledWith(STRINGS.CLOSE_SETTINGS_SAVE_THREW_LOG('bad field', err.stack));
    expect(await press()).toBe(true);
  });

  it('stops again once a save has worked in between', async () => {
    let failed = true;
    const press = createPrepareToQuit({ ...project(false), persistAppSettings: async () => ({ failed, error: 'disk full' }) });
    expect(await press()).toBe(false);
    failed = false;
    expect(await press()).toBe(true);
    failed = true;
    expect(await press()).toBe(false);
  });

  it('takes the last toast down when the next press gets as far as saving', async () => {
    const shown = { remove: vi.fn() };
    toast.showToast.mockReturnValueOnce(shown);
    const press = createPrepareToQuit({ ...project(false), persistAppSettings: async () => ({ failed: true, error: 'disk full' }) });
    await press();
    expect(shown.remove).not.toHaveBeenCalled();
    await press();
    expect(shown.remove).toHaveBeenCalledTimes(1);
  });
});
