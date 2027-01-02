import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest';

// Restart to Apply and Download & Install end Studio as the window close
// does, so they mark Studio as closing too, and clear it when Studio stays
// open (#2012 review).
const listeners = vi.hoisted(() => ({}));
const toast = vi.hoisted(() => {
  const state = { closing: false };
  return {
    state,
    setClosing: vi.fn((on) => { state.closing = on; }),
    isClosing: () => state.closing,
    showToast: vi.fn(),
  };
});
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name, fn) => { listeners[name] = fn; return Promise.resolve(() => {}); }),
}));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setTitle: async () => {} }) }));
vi.mock('./ipc_bridge.js', () => ({
  checkForUpdate: vi.fn(),
  downloadUpdate: vi.fn(),
  installUpdate: vi.fn(),
  restartApp: vi.fn(),
  getAppVersion: vi.fn(async () => null),
  isDebugBuild: vi.fn(async () => false),
  localGitBranch: vi.fn(async () => null),
}));
vi.mock('./plain_window.js', () => ({ createPlainWindow: () => ({ open: vi.fn() }) }));
vi.mock('./os_notifications.js', () => ({ notify: vi.fn() }));
vi.mock('./update_chip.js', () => ({ showUpdateChip: vi.fn(), updateButtonsView: vi.fn(), RECHECK_MS: 60000 }));
vi.mock('./download_progress.js', () => ({ updateDownloadLine: vi.fn(), showBytes: vi.fn(), showSliding: vi.fn() }));
vi.mock('./whats_new.js', () => ({ showPendingNotes: vi.fn() }));
vi.mock('./toast.js', () => toast);

const { initUpdater } = await import('./updater_pane.js');
const { downloadUpdate, installUpdate, restartApp } = await import('./ipc_bridge.js');
const { STRINGS } = await import('./strings.js');

const elements = {};
function element() {
  return { style: {}, handlers: {}, addEventListener(type, fn) { this.handlers[type] = fn; } };
}
const click = (id) => elements[id].handlers.click();

beforeAll(async () => {
  vi.stubGlobal('document', { querySelector: (id) => (elements[id] ??= element()) });
  await initUpdater({ settings: { auto_check_updates: false }, persistSettings: async () => {}, prepareToQuit: async () => true, isReviewing: () => false });
});

beforeEach(() => {
  toast.state.closing = false;
  toast.setClosing.mockClear();
  toast.showToast.mockClear();
});

afterEach(() => {
  vi.unstubAllEnvs();
});

describe('the update buttons mark Studio as closing (#2012)', () => {
  it('Restart to Apply marks Studio as closing before it restarts', async () => {
    restartApp.mockImplementationOnce(async () => {
      expect(toast.state.closing).toBe(true);
    });
    await click('#restart-to-apply-btn');
    expect(restartApp).toHaveBeenCalledTimes(1);
    expect(toast.setClosing.mock.calls).toEqual([[true]]);
  });

  it('a restart that fails clears the flag, so its error shows', async () => {
    restartApp.mockRejectedValueOnce(new Error('restart refused'));
    await expect(click('#restart-to-apply-btn')).rejects.toThrow('restart refused');
    expect(toast.setClosing.mock.calls).toEqual([[true], [false]]);
  });

  it('the install step marks Studio as closing', () => {
    listeners.update_installing();
    expect(toast.state.closing).toBe(true);
  });

  it('an install that fails after its install step began clears the flag and shows the failure', async () => {
    vi.stubEnv('DEV', false);
    installUpdate.mockImplementationOnce(async () => {
      listeners.update_installing();
      throw new Error('installer refused');
    });
    click('#download-install-update-btn');
    const failed = STRINGS.IPC.updateInstallFailed(new Error('installer refused'));
    await vi.waitFor(() => expect(elements['#update-status-text'].textContent).toBe(failed));
    expect(toast.setClosing.mock.calls).toEqual([[true], [false]]);
    expect(toast.showToast).toHaveBeenCalledWith(failed, 'error');
  });

  it('a download that fails before the install step shows nothing more than ipc_bridge.js did', async () => {
    vi.stubEnv('DEV', false);
    downloadUpdate.mockRejectedValueOnce(new Error('offline'));
    click('#download-install-update-btn');
    const failed = STRINGS.IPC.updateInstallFailed(new Error('offline'));
    await vi.waitFor(() => expect(elements['#update-status-text'].textContent).toBe(failed));
    expect(toast.setClosing).not.toHaveBeenCalled();
    expect(toast.showToast).not.toHaveBeenCalled();
  });
});
