import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// Test OBS capture with the backend, OBS and Steam mocked: what its checks
// do before any of them is started (#2409's review).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
const ipc = vi.hoisted(() => ({
  hookDllMissing: vi.fn(),
  startCaptureBatch: vi.fn(),
  cancelCaptureBatch: vi.fn(() => Promise.resolve()),
  checkEngineProcesses: vi.fn(() => Promise.resolve(false)),
  obsTestClip: vi.fn(() => new Promise(() => {})),
  obsTestWatchStart: vi.fn(),
  obsTestAnalyze: vi.fn(),
  obsTestCancel: vi.fn(() => Promise.resolve()),
  obsTestDeleteTake: vi.fn(() => Promise.resolve()),
}));
vi.mock('./ipc_bridge.js', () => ipc);
vi.mock('./capture_pane.js', () => ({
  batchSettingsPayload: vi.fn(() => ({ hlae_path: 'C:/HLAE/HLAE.exe', custom_commands: [] })),
  isCaptureRunning: () => false,
}));
const obs = vi.hoisted(() => ({
  runObsConnectionTest: vi.fn(() => Promise.resolve()),
  launchObsAndRetry: vi.fn(() => Promise.resolve(true)),
}));
vi.mock('./obs_connection_ui.js', () => obs);
vi.mock('./obs_status.js', () => ({ isObsConnected: () => false }));
const steam = vi.hoisted(() => ({ ensureSteamReady: vi.fn(() => Promise.resolve(true)) }));
vi.mock('./steam_guard.js', () => steam);
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));

const { createObsCaptureTest } = await import('./obs_capture_test.js');

/** A stand-in for each element the test buttons use. */
function element() {
  const handlers = {};
  return {
    handlers,
    hidden: true,
    disabled: false,
    textContent: '',
    dataset: {},
    style: {},
    classList: { toggle() {} },
    addEventListener: (type, fn) => { handlers[type] = fn; },
    replaceChildren() {},
    appendChild() {},
  };
}

let elements;

beforeEach(() => {
  elements = {};
  globalThis.document = {
    getElementById: (id) => (elements[id] ??= element()),
    querySelector: () => null,
  };
  Object.values(ipc).forEach((fn) => fn.mockClear());
  Object.values(obs).forEach((fn) => fn.mockClear());
  steam.ensureSteamReady.mockClear();
});

afterEach(() => { delete globalThis.document; });

const TEXT = "DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:/Studio/goldsrc-hooks, ...";

describe('Test OBS capture without the hook DLL (#2409)', () => {
  it('is refused before OBS, Steam or the test clip is started', async () => {
    ipc.hookDllMissing.mockResolvedValue(TEXT);
    createObsCaptureTest({ getState: () => ({}) });
    await elements['obs-capture-test-btn'].handlers.click();
    expect(elements['obs-test-result'].textContent).toBe(TEXT);
    expect(elements['obs-test-result'].dataset.kind).toBe('error');
    expect(obs.runObsConnectionTest).not.toHaveBeenCalled();
    expect(obs.launchObsAndRetry).not.toHaveBeenCalled();
    expect(steam.ensureSteamReady).not.toHaveBeenCalled();
    expect(ipc.obsTestClip).not.toHaveBeenCalled();
    expect(ipc.startCaptureBatch).not.toHaveBeenCalled();
    // The buttons come back for another try.
    expect(elements['obs-capture-test-btn'].disabled).toBe(false);
  });

  it('names the setting where the new look has it', async () => {
    globalThis.document.documentElement = { classList: { contains: (name) => name === 'new-ui' } };
    ipc.hookDllMissing.mockResolvedValue('pick it in Configuration > Paths > GoldSrc Hooks DLL.');
    createObsCaptureTest({ getState: () => ({}) });
    await elements['obs-capture-test-btn'].handlers.click();
    expect(elements['obs-test-result'].textContent).toBe('pick it in Settings, under Advanced > Hook DLL.');
  });

  it('Find my highest steady FPS is refused the same way, once', async () => {
    ipc.hookDllMissing.mockResolvedValue(TEXT);
    createObsCaptureTest({ getState: () => ({}) });
    await elements['obs-fps-ladder-btn'].handlers.click();
    expect(elements['obs-test-result'].textContent).toBe(TEXT);
    expect(ipc.hookDllMissing).toHaveBeenCalledTimes(1);
    expect(obs.launchObsAndRetry).not.toHaveBeenCalled();
    expect(ipc.obsTestClip).not.toHaveBeenCalled();
  });

  it('goes on to OBS when the hook DLL is found', async () => {
    ipc.hookDllMissing.mockResolvedValue(null);
    createObsCaptureTest({ getState: () => ({}) });
    elements['obs-capture-test-btn'].handlers.click();
    await vi.waitFor(() => expect(obs.launchObsAndRetry).toHaveBeenCalled());
    expect(ipc.hookDllMissing).toHaveBeenCalledWith('', null);
  });
});
