import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// Watch in Game and Test Capture with the backend, the Capture tab and Steam
// mocked: a missing hook DLL refuses each before its Google Drive question
// and copy (#2409's review).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
const ipc = vi.hoisted(() => ({
  hookDllMissing: vi.fn(),
  watchHookDllMissing: vi.fn(),
  watchInGame: vi.fn(() => new Promise(() => {})),
  startCaptureBatch: vi.fn(() => new Promise(() => {})),
  checkEngineProcesses: vi.fn(() => Promise.resolve(false)),
  runningGameForBatch: vi.fn(() => Promise.resolve(null)),
  revealInExplorer: vi.fn(() => Promise.resolve()),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./ipc_bridge.js', () => ipc);
vi.mock('./capture_pane.js', () => ({
  batchSettingsPayload: vi.fn(() => ({ hlae_path: 'C:/HLAE/HLAE.exe', game_path: 'C:/Game/hl.exe', custom_commands: [] })),
  isCaptureRunning: () => false,
  isCaptureStarting: () => false,
  getCommandsState: () => ({ init_commands: [], custom_commands: [] }),
}));
vi.mock('./batch_catch_up.js', () => ({ isBatchStillRunningInGame: () => false }));
const steam = vi.hoisted(() => ({ ensureSteamReady: vi.fn(() => Promise.resolve(true)) }));
vi.mock('./steam_guard.js', () => steam);
vi.mock('./missing_wads.js', () => ({ confirmMissingWads: vi.fn(() => Promise.resolve(true)) }));
vi.mock('./map_build_confirm.js', () => ({ confirmOpenGameMapBuilds: vi.fn(() => Promise.resolve(true)) }));
const toast = vi.hoisted(() => ({ showToast: vi.fn() }));
vi.mock('./toast.js', () => toast);

const { createWatchInGame } = await import('./watch_in_game.js');
const { TRY_EVENT, setTryBusy } = await import('./watch_in_game_logic.js');
const { STRINGS } = await import('./strings.js');

const TEXT = "DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:/Studio/goldsrc-hooks, ...";
const STREAK = { source_demo: 'G:/My Drive/demos/a.dem', kills: [{ tick: 1 }] };

/** A stand-in for each element the strip uses. */
function element() {
  return { hidden: true, textContent: '', style: {}, classList: { toggle() {} }, querySelector: () => null };
}

let elements;
let onTry;

beforeEach(() => {
  elements = {};
  onTry = null;
  globalThis.document = {
    getElementById: (id) => (elements[id] ??= element()),
    querySelector: () => null,
    querySelectorAll: () => [],
    addEventListener: (type, fn) => { if (type === TRY_EVENT) onTry = fn; },
    dispatchEvent: () => true,
  };
  Object.values(ipc).forEach((fn) => fn.mockClear());
  steam.ensureSteamReady.mockClear();
  toast.showToast.mockClear();
  setTryBusy(false);
});

afterEach(() => { delete globalThis.document; });

/** Clicks `action`'s Try button on STREAK and lets its awaits settle. */
async function click(action, demo = { name: 'a.dem' }) {
  onTry({ detail: { action, demo, streak: STREAK } });
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

describe('a demo damaged before its map starts', () => {
  it.each(['watch', 'test'])('%s says why and starts nothing', async (action) => {
    const offerLocalCopies = vi.fn(() => Promise.resolve(true));
    createWatchInGame({ getState: () => ({}), offerLocalCopies });
    await click(action, { name: 'bad.dem', damage: {}, signon_maps: [] });
    expect(toast.showToast.mock.calls).toEqual([[STRINGS.NO_MAP_DEMOS.notPlayed('bad.dem'), 'warning']]);
    [offerLocalCopies, steam.ensureSteamReady, ipc.watchInGame, ipc.startCaptureBatch].forEach((fn) => expect(fn).not.toHaveBeenCalled());
  });
});

describe('the Try buttons without the hook DLL (#2409)', () => {
  it('Test Capture is refused before the Google Drive question, Steam and its batch', async () => {
    ipc.hookDllMissing.mockResolvedValue(TEXT);
    const offerLocalCopies = vi.fn(() => Promise.resolve(true));
    createWatchInGame({ getState: () => ({}), offerLocalCopies });
    await click('test');
    expect(offerLocalCopies).not.toHaveBeenCalled();
    expect(ipc.checkEngineProcesses).not.toHaveBeenCalled();
    expect(steam.ensureSteamReady).not.toHaveBeenCalled();
    expect(ipc.startCaptureBatch).not.toHaveBeenCalled();
    expect(toast.showToast).toHaveBeenCalledWith(`Test Capture did not start: ${TEXT}`, 'error', 8000);
    expect(elements['watch-progress-text'].textContent).toBe(`Test Capture did not start: ${TEXT}`);
    expect(ipc.watchHookDllMissing).not.toHaveBeenCalled();
  });

  it('Watch in Game is refused before the Google Drive question, Steam and the watch', async () => {
    ipc.watchHookDllMissing.mockResolvedValue(TEXT);
    const offerLocalCopies = vi.fn(() => Promise.resolve(true));
    createWatchInGame({ getState: () => ({}), offerLocalCopies });
    await click('watch');
    expect(offerLocalCopies).not.toHaveBeenCalled();
    expect(steam.ensureSteamReady).not.toHaveBeenCalled();
    expect(ipc.watchInGame).not.toHaveBeenCalled();
    expect(toast.showToast).toHaveBeenCalledWith(`Watch in Game did not start: ${TEXT}`, 'error', 8000);
    expect(ipc.hookDllMissing).not.toHaveBeenCalled();
  });

  it("the strip's line names the new look's Settings, as the toast does", async () => {
    document.documentElement = { classList: { contains: (name) => name === 'new-ui' } };
    ipc.watchHookDllMissing.mockResolvedValue('No hook DLL. Pick it in Configuration > Paths > GoldSrc Hooks DLL.');
    createWatchInGame({ getState: () => ({}), offerLocalCopies: vi.fn(() => Promise.resolve(true)) });
    await click('watch');
    expect(elements['watch-progress-text'].textContent)
      .toBe('Watch in Game did not start: No hook DLL. Pick it in Settings, under Advanced > Hook DLL.');
  });

  it('lets the buttons go for another try after a refusal', async () => {
    ipc.hookDllMissing.mockResolvedValue(TEXT);
    createWatchInGame({ getState: () => ({}), offerLocalCopies: vi.fn(() => Promise.resolve(true)) });
    await click('test');
    ipc.hookDllMissing.mockResolvedValue(null);
    await click('test');
    expect(ipc.startCaptureBatch).toHaveBeenCalledTimes(1);
  });

  it('goes on to the Google Drive question and the batch when the hook DLL is found', async () => {
    ipc.hookDllMissing.mockResolvedValue(null);
    ipc.watchHookDllMissing.mockResolvedValue(null);
    const offerLocalCopies = vi.fn(() => Promise.resolve(true));
    createWatchInGame({ getState: () => ({}), offerLocalCopies });
    await click('test');
    expect(offerLocalCopies).toHaveBeenCalledWith(STREAK.source_demo);
    expect(ipc.startCaptureBatch).toHaveBeenCalledTimes(1);
    setTryBusy(false);
    await click('watch');
    expect(offerLocalCopies).toHaveBeenCalledTimes(2);
    expect(ipc.watchInGame).toHaveBeenCalledTimes(1);
  });
});
