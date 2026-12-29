import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest';

// Restart to Apply and Download & Install end Studio without the window's
// close request, so each runs close_guard.js's prepareToQuit first and goes
// on only when it resolves true; Download & Install only saves before the
// download, and asks about running work once it ends, before the install
// closes Studio (#2206).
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
vi.mock('./toast.js', () => toast);

const { initUpdater } = await import('./updater_pane.js');
const { downloadUpdate, installUpdate, restartApp } = await import('./ipc_bridge.js');
const { isEnding, setEnding } = await import('./running_work.js');
const { showToast, setClosing, state: closingState } = toast;

const elements = {};
function element() {
  return { style: {}, handlers: {}, addEventListener(type, fn) { this.handlers[type] = fn; } };
}
const click = (id) => elements[id].handlers.click();
const prepareToQuit = vi.fn();
const batchGuard = { onChange: () => {}, refuseDuringBatch: vi.fn(() => false) };

beforeAll(async () => {
  vi.stubGlobal('document', { querySelector: (id) => (elements[id] ??= element()) });
  await initUpdater({ settings: { auto_check_updates: false }, persistSettings: async () => {}, batchGuard, prepareToQuit });
});

beforeEach(() => {
  prepareToQuit.mockReset();
  restartApp.mockClear();
  downloadUpdate.mockClear();
  installUpdate.mockClear();
  batchGuard.refuseDuringBatch.mockClear();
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

  it('asks as a restart', async () => {
    prepareToQuit.mockResolvedValueOnce(true);
    await click('#restart-to-apply-btn');
    expect(prepareToQuit.mock.calls).toEqual([['restart']]);
  });

  it('during a batch asks nothing and does not restart', async () => {
    batchGuard.refuseDuringBatch.mockReturnValueOnce(true);
    await click('#restart-to-apply-btn');
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(restartApp).not.toHaveBeenCalled();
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

  it('asks about running work only once the download is in, and as an install', async () => {
    prepareToQuit.mockResolvedValue(true);
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(installUpdate).toHaveBeenCalledTimes(1));
    expect(prepareToQuit.mock.calls).toEqual([[undefined], ['install']]);
  });

  it('installs nothing when a batch started during the download', async () => {
    prepareToQuit.mockResolvedValue(true);
    batchGuard.refuseDuringBatch.mockReturnValueOnce(false).mockReturnValueOnce(true);
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(batchGuard.refuseDuringBatch).toHaveBeenCalledTimes(2));
    await Promise.resolve();
    expect(installUpdate).not.toHaveBeenCalled();
    expect(prepareToQuit).toHaveBeenCalledTimes(1);
  });

  it('lets work start again when the install fails', async () => {
    prepareToQuit.mockImplementation(async () => { setEnding(true); return true; });
    installUpdate.mockRejectedValueOnce('no installer');
    await click('#download-install-update-btn');
    await vi.waitFor(() => expect(installUpdate).toHaveBeenCalledTimes(1));
    await vi.waitFor(() => expect(isEnding()).toBe(false));
  });

});
