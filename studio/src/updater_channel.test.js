import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// The update window offers what the picked channel has: an offer of the
// channel picked before would still be what Download & Install installs.
const ipc = vi.hoisted(() => ({ checks: {} }));
const notify = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setTitle: async () => {} }) }));
vi.mock('./ipc_bridge.js', () => ({
  checkForUpdate: vi.fn((channel) => ipc.checks[channel]()),
  downloadUpdate: vi.fn(),
  installUpdate: vi.fn(),
  restartApp: vi.fn(),
  getAppVersion: vi.fn(async () => null),
  isDebugBuild: vi.fn(async () => false),
  localGitBranch: vi.fn(async () => null),
}));
vi.mock('./plain_window.js', () => ({ createPlainWindow: () => ({ open: vi.fn() }) }));
vi.mock('./os_notifications.js', () => ({ notify }));
vi.mock('./whats_new.js', () => ({ showPendingNotes: vi.fn() }));
vi.mock('./app_menu.js', () => ({ setMenuItemLabel: vi.fn() }));
vi.mock('./download_progress.js', () => ({ updateDownloadLine: vi.fn(), showBytes: vi.fn(), showSliding: vi.fn() }));

const { STRINGS } = await import('./strings.js');
const settle = () => new Promise((resolve) => { setTimeout(resolve, 5); });

let elements;
let initUpdater;
let checkForUpdate;
let downloadUpdate;
let installUpdate;
const at = (id) => (elements[id] ??= element());
function element() {
  return { style: {}, handlers: {}, addEventListener(type, fn) { (this.handlers[type] ??= []).push(fn); }, fire(type) { (this.handlers[type] || []).forEach((fn) => fn()); } };
}
const offered = () => at('#download-install-update-btn').style.display === 'inline-block';
const chip = () => at('#update-chip');
function pick(channel) {
  at('#config-update-channel').value = channel;
  at('#config-update-channel').fire('change');
}

beforeEach(async () => {
  elements = {};
  notify.mockClear();
  vi.resetModules(); // the pane keeps what it found in module state
  vi.stubEnv('DEV', false);
  vi.stubGlobal('document', { querySelector: at });
  ({ initUpdater } = await import('./updater_pane.js'));
  ({ checkForUpdate, downloadUpdate, installUpdate } = await import('./ipc_bridge.js'));
  downloadUpdate.mockReset().mockImplementation(() => new Promise(() => {}));
  checkForUpdate.mockClear();
  installUpdate.mockClear();
  ipc.checks = {
    experimental: async () => ({ version: '0.3.1-30', current_version: '0.3.1-29' }),
    stable: async () => null,
  };
});

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

async function startOn(channel) {
  at('#config-update-channel').value = channel;
  await initUpdater({ settings: { update_channel: channel }, persistSettings: async () => {}, prepareToQuit: async () => true, isReviewing: () => false });
  await settle();
}

describe('the update offer and the picked channel', () => {
  it('another channel takes the last one\'s offer away and asks for its own', async () => {
    await startOn('experimental');
    expect(offered()).toBe(true);
    pick('stable');
    expect(offered()).toBe(false);
    await settle();
    expect(checkForUpdate.mock.calls.map(([channel]) => channel)).toEqual(['experimental', 'stable']);
    expect(at('#update-status-text').textContent).toBe(STRINGS.UPDATE_MODAL.STATUS_UP_TO_DATE);
    expect(chip().hidden).toBe(true);
  });

  it('a slow check of the channel picked before changes nothing when it ends', async () => {
    let answer;
    ipc.checks.experimental = () => new Promise((resolve) => { answer = resolve; });
    await startOn('experimental');
    pick('stable');
    await settle();
    answer({ version: '0.3.1-30', current_version: '0.3.1-29' });
    await settle();
    expect(offered()).toBe(false);
    expect(at('#update-status-text').textContent).toBe(STRINGS.UPDATE_MODAL.STATUS_UP_TO_DATE);
  });

  it('a download under way keeps its own status', async () => {
    await startOn('experimental');
    at('#download-install-update-btn').fire('click');
    await settle();
    pick('stable');
    await settle();
    expect(at('#update-status-text').textContent).toBe(STRINGS.UPDATE_MODAL.STATUS_DOWNLOADING);
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
  });

  it('Check Now leaves the status of a download under way alone', async () => {
    await startOn('experimental');
    at('#download-install-update-btn').fire('click');
    await settle();
    at('#check-updates-now-btn').fire('click');
    await settle();
    expect(at('#update-status-text').textContent).toBe(STRINGS.UPDATE_MODAL.STATUS_DOWNLOADING);
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
  });

  it('a channel picked during a download that then stops is asked for its own', async () => {
    let stop;
    downloadUpdate.mockImplementation(() => new Promise((_, reject) => { stop = reject; }));
    await startOn('experimental');
    at('#download-install-update-btn').fire('click');
    await settle();
    pick('stable');
    stop(new Error('connection lost'));
    await settle();
    expect(checkForUpdate.mock.calls.map(([channel]) => channel)).toEqual(['experimental', 'stable']);
    expect(offered()).toBe(false);
    expect(chip().hidden).toBe(true);
  });

  it('a channel picked during a download that ends well is asked for its own, and nothing installs', async () => {
    let end;
    downloadUpdate.mockImplementation(() => new Promise((resolve) => { end = resolve; }));
    await startOn('experimental');
    at('#download-install-update-btn').fire('click');
    await settle();
    pick('stable');
    end();
    await settle();
    expect(installUpdate).not.toHaveBeenCalled();
    expect(checkForUpdate.mock.calls.map(([channel]) => channel)).toEqual(['experimental', 'stable']);
    expect(offered()).toBe(false);
  });

  it('a download that stops on the same channel keeps its offer', async () => {
    downloadUpdate.mockRejectedValue(new Error('connection lost'));
    await startOn('experimental');
    at('#download-install-update-btn').fire('click');
    await settle();
    expect(offered()).toBe(true);
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
  });

  it('an older version is offered as going back, with no news of an update', async () => {
    ipc.checks.stable = async () => ({ version: '0.2.2', current_version: '0.3.0-27' });
    await startOn('stable');
    expect(offered()).toBe(true);
    expect(chip().textContent).toBe('Go back to 0.2.2');
    expect(at('#update-status-text').textContent).toContain('older than your v0.3.0-27');
    expect(notify).not.toHaveBeenCalled();
  });
});
