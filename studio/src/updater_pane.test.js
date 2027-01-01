import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest';

// Restart to Apply and Download & Install end Studio without the window's
// close request, so each runs close_guard.js's prepareToQuit first and goes
// on only when it resolves true; Download & Install asks again once the
// download ends, before the install closes Studio, and neither runs while a
// Review is running or a project is being saved (#2206).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setTitle: async () => {} }) }));
vi.mock('./ipc_bridge.js', () => ({
  checkForUpdate: vi.fn(),
  downloadUpdate: vi.fn(async () => {}),
  installUpdate: vi.fn(async () => {}),
  restartApp: vi.fn(async () => {}),
  getAppVersion: vi.fn(async () => null),
  isDebugBuild: vi.fn(async () => false),
  localGitBranch: vi.fn(async () => null),
}));
vi.mock('./os_notifications.js', () => ({ notify: vi.fn() }));
vi.mock('./update_chip.js', () => ({ showUpdateChip: vi.fn(), updateButtonsView: vi.fn(), RECHECK_MS: 60000 }));
vi.mock('./download_progress.js', () => ({ updateDownloadLine: vi.fn(), showBytes: vi.fn(), showSliding: vi.fn() }));
vi.mock('./whats_new.js', () => ({ showPendingNotes: vi.fn() }));
const toast = vi.hoisted(() => {
  const state = { closing: false };
  return { state, setClosing: vi.fn((on) => { state.closing = on; }), isClosing: () => state.closing, showToast: vi.fn() };
});
vi.mock('./plain_window.js', () => ({ createPlainWindow: () => ({ open: vi.fn() }) }));
vi.mock('./toast.js', () => toast);
const { isSavingProject } = vi.hoisted(() => ({ isSavingProject: vi.fn(() => false) }));
vi.mock('./project_file_writes.js', () => ({ isSavingProject }));

const { initUpdater } = await import('./updater_pane.js');
const { downloadUpdate, installUpdate, restartApp } = await import('./ipc_bridge.js');
const { STRINGS } = await import('./strings.js');
const { showToast, setClosing, state: closingState } = toast;

const elements = {};
function element() {
  return { style: {}, handlers: {}, addEventListener(type, fn) { this.handlers[type] = fn; } };
}
const click = (id) => elements[id].handlers.click();
const prepareToQuit = vi.fn();
const batchGuard = { onChange: () => {}, refuseDuringBatch: vi.fn(() => false) };
const isReviewing = vi.fn(() => false);

beforeAll(async () => {
  vi.stubGlobal('document', { querySelector: (id) => (elements[id] ??= element()) });
  await initUpdater({ settings: { auto_check_updates: false }, persistSettings: async () => {}, batchGuard, prepareToQuit, isReviewing });
});

beforeEach(() => {
  prepareToQuit.mockReset();
  restartApp.mockClear();
  downloadUpdate.mockClear();
  installUpdate.mockClear();
  batchGuard.refuseDuringBatch.mockClear();
  isReviewing.mockReset();
  isReviewing.mockReturnValue(false);
  isSavingProject.mockReset();
  isSavingProject.mockReturnValue(false);
  showToast.mockClear();
  setClosing.mockClear();
  closingState.closing = false;
  // Download & Install does nothing on a local or debug build.
  vi.stubEnv('DEV', false);
});

afterEach(() => {
  vi.unstubAllEnvs();
});

describe('Restart to Apply (#2206)', () => {
  it('restarts only once the steps before quitting are done', async () => {
    let finish;
    prepareToQuit.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    const restart = click('#restart-to-apply-btn');
    await vi.waitFor(() => expect(prepareToQuit).toHaveBeenCalledTimes(1));
    expect(restartApp).not.toHaveBeenCalled();
    finish(true);
    await restart;
    expect(restartApp).toHaveBeenCalledTimes(1);
  });

  it('does not restart when the user cancels a prompt', async () => {
    prepareToQuit.mockResolvedValueOnce(false);
    await click('#restart-to-apply-btn');
    expect(restartApp).not.toHaveBeenCalled();
    // Studio stays open, so its errors must still show (#2012).
    expect(setClosing).not.toHaveBeenCalled();
  });

  it('during a batch asks nothing and does not restart', async () => {
    batchGuard.refuseDuringBatch.mockReturnValueOnce(true);
    await click('#restart-to-apply-btn');
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(restartApp).not.toHaveBeenCalled();
  });

  it('while a Review runs says so and does not restart', async () => {
    isReviewing.mockReturnValue(true);
    await click('#restart-to-apply-btn');
    expect(showToast).toHaveBeenCalledTimes(1);
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(restartApp).not.toHaveBeenCalled();
  });

  it('while a project is still being saved says so and does not restart, then does once it is done', async () => {
    isSavingProject.mockReturnValueOnce(true);
    await click('#restart-to-apply-btn');
    expect(showToast).toHaveBeenCalledWith(STRINGS.UPDATE_MODAL.PROJECT_SAVING_TOAST, 'warning');
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(restartApp).not.toHaveBeenCalled();
    prepareToQuit.mockResolvedValueOnce(true);
    await click('#restart-to-apply-btn');
    expect(restartApp).toHaveBeenCalledTimes(1);
  });
});

describe('Download & Install (#2206)', () => {
  it('starts the download only once the steps before quitting are done', async () => {
    let finish;
    prepareToQuit.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    const install = click('#download-install-update-btn');
    await vi.waitFor(() => expect(prepareToQuit).toHaveBeenCalledTimes(1));
    expect(downloadUpdate).not.toHaveBeenCalled();
    finish(true);
    await install;
    await vi.waitFor(() => expect(downloadUpdate).toHaveBeenCalledTimes(1));
  });

  it('downloads nothing when the user cancels a prompt', async () => {
    prepareToQuit.mockResolvedValueOnce(false);
    await click('#download-install-update-btn');
    await Promise.resolve();
    expect(downloadUpdate).not.toHaveBeenCalled();
  });

  it('during a batch asks nothing and downloads nothing', async () => {
    batchGuard.refuseDuringBatch.mockReturnValueOnce(true);
    await click('#download-install-update-btn');
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(downloadUpdate).not.toHaveBeenCalled();
  });

  it('asks again once the download ends, and installs only after that', async () => {
    prepareToQuit.mockResolvedValueOnce(true);
    let finishDownload;
    downloadUpdate.mockReturnValueOnce(new Promise((resolve) => { finishDownload = resolve; }));
    let secondAnswer;
    prepareToQuit.mockReturnValueOnce(new Promise((resolve) => { secondAnswer = resolve; }));
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(downloadUpdate).toHaveBeenCalledTimes(1));
    expect(prepareToQuit).toHaveBeenCalledTimes(1);
    finishDownload();
    await vi.waitFor(() => expect(prepareToQuit).toHaveBeenCalledTimes(2));
    expect(installUpdate).not.toHaveBeenCalled();
    secondAnswer(true);
    await vi.waitFor(() => expect(installUpdate).toHaveBeenCalledTimes(1));
  });

  it('keeps the download and installs nothing when the user cancels after it', async () => {
    prepareToQuit.mockResolvedValueOnce(true).mockResolvedValueOnce(false);
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(prepareToQuit).toHaveBeenCalledTimes(2));
    await Promise.resolve();
    expect(downloadUpdate).toHaveBeenCalledTimes(1);
    expect(installUpdate).not.toHaveBeenCalled();
    expect(setClosing).not.toHaveBeenCalled();
  });

  it('installs nothing when a Review started during the download', async () => {
    prepareToQuit.mockResolvedValue(true);
    let finishDownload;
    downloadUpdate.mockReturnValueOnce(new Promise((resolve) => { finishDownload = resolve; }));
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(downloadUpdate).toHaveBeenCalledTimes(1));
    isReviewing.mockReturnValue(true);
    finishDownload();
    await vi.waitFor(() => expect(showToast).toHaveBeenCalledTimes(1));
    await Promise.resolve();
    expect(installUpdate).not.toHaveBeenCalled();
    expect(prepareToQuit).toHaveBeenCalledTimes(1);
  });

  it('installs nothing when a save started during the download is still being written', async () => {
    prepareToQuit.mockResolvedValue(true);
    isSavingProject.mockReturnValueOnce(false).mockReturnValueOnce(true);
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(showToast).toHaveBeenCalledWith(STRINGS.UPDATE_MODAL.PROJECT_SAVING_TOAST, 'warning'));
    await Promise.resolve();
    expect(downloadUpdate).toHaveBeenCalledTimes(1);
    expect(installUpdate).not.toHaveBeenCalled();
  });

  it('while a Review runs says so and downloads nothing', async () => {
    isReviewing.mockReturnValue(true);
    await click('#download-install-update-btn');
    expect(showToast).toHaveBeenCalledTimes(1);
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(downloadUpdate).not.toHaveBeenCalled();
  });
});
