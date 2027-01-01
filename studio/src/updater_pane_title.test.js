import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// The window title shows an experimental build's whole version, run number
// included, and leaves the placeholder version out of a build made on this PC.
const win = vi.hoisted(() => ({ setTitle: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => win }));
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

const { initUpdater } = await import('./updater_pane.js');
const { getAppVersion, isDebugBuild, localGitBranch } = await import('./ipc_bridge.js');

const elements = {};
function element() {
  return { style: {}, handlers: {}, addEventListener(type, fn) { this.handlers[type] = fn; } };
}

async function titleFor({ version, dev = false, debug = false, branch = null, port = '' }) {
  vi.stubEnv('DEV', dev);
  vi.stubGlobal('window', { location: { port } });
  getAppVersion.mockResolvedValue(version);
  isDebugBuild.mockResolvedValue(debug);
  localGitBranch.mockResolvedValue(branch);
  await initUpdater({ settings: { auto_check_updates: false }, prepareToQuit: async () => true });
  await vi.waitFor(() => expect(win.setTitle).toHaveBeenCalled());
  return win.setTitle.mock.calls[0][0];
}

beforeEach(() => {
  win.setTitle.mockClear();
  vi.stubGlobal('document', { querySelector: (id) => (elements[id] ??= element()) });
});

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe('window title', () => {
  it('an experimental build shows its whole version, run number included', async () => {
    expect(await titleFor({ version: '0.2.2-25' })).toBe('DoD Studio — v0.2.2-25 (experimental build)');
  });

  it('a stable build shows its version alone', async () => {
    expect(await titleFor({ version: '0.2.2' })).toBe('DoD Studio — v0.2.2');
  });

  it('a local build leaves out the placeholder version', async () => {
    expect(await titleFor({ version: '0.1.0', dev: true, branch: 'dev', port: '1420' }))
      .toBe('DoD Studio (local build - dev - port 1420)');
  });

  it('a debug build leaves out the placeholder version', async () => {
    expect(await titleFor({ version: '0.1.0', debug: true, branch: 'dev' })).toBe('DoD Studio (debug build - dev)');
    win.setTitle.mockClear();
    expect(await titleFor({ version: '0.1.0', debug: true })).toBe('DoD Studio (debug build)');
  });

  it('a release build made on this PC leaves out the placeholder version', async () => {
    expect(await titleFor({ version: '0.1.0', branch: 'dev' })).toBe('DoD Studio (local release build - dev)');
  });

  it('the About and update windows still show the whole version', async () => {
    await titleFor({ version: '0.2.2-25' });
    expect(elements['#about-modal-version'].textContent).toContain('0.2.2-25');
    expect(elements['#update-modal-current-version'].textContent).toContain('0.2.2-25');
  });
});
