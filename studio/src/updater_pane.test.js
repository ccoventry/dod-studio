import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest';

// Restart to Apply and Download & Install end Studio without the window's
// close request, so each runs close_guard.js's prepareToQuit first and goes
// on only when it resolves true (#2206).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setTitle: async () => {} }) }));
vi.mock('./ipc_bridge.js', () => ({
  checkForUpdate: vi.fn(),
  downloadAndInstallUpdate: vi.fn(async () => {}),
  restartApp: vi.fn(async () => {}),
  getAppVersion: vi.fn(async () => null),
  isDebugBuild: vi.fn(async () => false),
  localGitBranch: vi.fn(async () => null),
}));
vi.mock('./os_notifications.js', () => ({ notify: vi.fn() }));
vi.mock('./update_chip.js', () => ({ showUpdateChip: vi.fn(), updateButtonsView: vi.fn(), RECHECK_MS: 60000 }));
vi.mock('./download_progress.js', () => ({ updateDownloadLine: vi.fn(), showBytes: vi.fn(), showSliding: vi.fn() }));
vi.mock('./whats_new.js', () => ({ showPendingNotes: vi.fn() }));

const { initUpdater } = await import('./updater_pane.js');
const { downloadAndInstallUpdate, restartApp } = await import('./ipc_bridge.js');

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
  downloadAndInstallUpdate.mockClear();
  batchGuard.refuseDuringBatch.mockClear();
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
    expect(downloadAndInstallUpdate).not.toHaveBeenCalled();
    finish(true);
    await install;
    await vi.waitFor(() => expect(downloadAndInstallUpdate).toHaveBeenCalledTimes(1));
  });

  it('downloads nothing when the user cancels a prompt', async () => {
    prepareToQuit.mockResolvedValueOnce(false);
    await click('#download-install-update-btn');
    await Promise.resolve();
    expect(downloadAndInstallUpdate).not.toHaveBeenCalled();
  });

  it('during a batch asks nothing and downloads nothing', async () => {
    batchGuard.refuseDuringBatch.mockReturnValueOnce(true);
    await click('#download-install-update-btn');
    expect(prepareToQuit).not.toHaveBeenCalled();
    expect(downloadAndInstallUpdate).not.toHaveBeenCalled();
  });
});
