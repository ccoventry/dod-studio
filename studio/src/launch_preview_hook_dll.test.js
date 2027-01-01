import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// Launch Preview's button with the backend, its questions and Steam mocked:
// a missing hook DLL refuses the preview before the demo file check and the
// Google Drive question and copy (#2409's review).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
const ipc = vi.hoisted(() => ({
  previewHookDllMissing: vi.fn(),
  hookDllMissing: vi.fn(() => Promise.resolve(null)),
  watchHookDllMissing: vi.fn(() => Promise.resolve(null)),
  launchDemoPreview: vi.fn(() => Promise.resolve([])),
  sendPreviewToRunningGame: vi.fn(() => Promise.resolve(null)),
  checkEngineProcesses: vi.fn(() => Promise.resolve(false)),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./ipc_bridge.js', async (importOriginal) => ({ ...(await importOriginal()), ...ipc }));
const toast = vi.hoisted(() => ({ showToast: vi.fn() }));
vi.mock('./toast.js', () => toast);
const steam = vi.hoisted(() => ({ ensureSteamReady: vi.fn(() => Promise.resolve(true)) }));
vi.mock('./steam_guard.js', () => steam);
vi.mock('./analyzer_pane.js', () => ({ openAnalyzerDemo: vi.fn() }));
vi.mock('./nav.js', () => ({ switchNavTab: vi.fn() }));
vi.mock('./running_game_guard.js', () => ({ closeGameWithOtherSettings: vi.fn(() => Promise.resolve(true)) }));
vi.mock('./copy_progress.js', () => ({
  previewIsStarting: () => false,
  toastPreviewCopies: vi.fn(),
  watchPreviewCopies: vi.fn(() => Promise.resolve(() => {})),
}));
vi.mock('./engine_build_warning.js', () => ({ warnUnsupportedEngineBuild: vi.fn() }));
vi.mock('./camera_data.js', () => ({ confirmNoCameraData: vi.fn(() => Promise.resolve(true)) }));
vi.mock('./missing_wads.js', () => ({ confirmMissingWads: vi.fn(() => Promise.resolve(true)) }));
const cutOff = vi.hoisted(() => ({
  confirmCutOffDemos: vi.fn(() => Promise.resolve({ go: true })),
  cutOffStopLine: vi.fn(() => ''),
  demoToPreview: vi.fn((demo) => demo),
}));
vi.mock('./cut_off_demos.js', () => cutOff);

const TEXT = "DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:/Studio/goldsrc-hooks, ...";
const DEMO = { name: 'a.dem', path: 'G:/My Drive/demos/a.dem', streaks: [{ selected: true, kills: [{ tick: 1 }] }] };

/** A stand-in for each element the button's click reads. */
function element(value = '') {
  const listeners = {};
  return {
    value,
    disabled: false,
    style: {},
    addEventListener: (type, fn) => { listeners[type] = fn; },
    focus() {},
    listeners,
  };
}

let elements;
let pane;
let ensureDemoFiles;
let offerLocalCopies;

beforeEach(async () => {
  vi.resetModules();
  elements = {
    '#btn-launch-preview': element(),
    '#hlae-path-input': element(' C:/HLAE/HLAE.exe '),
    '#hl-path-input': element('C:/Game/hl.exe'),
    '#goldsrc-hooks-dll-path-input': element(''),
  };
  let onLoaded = null;
  globalThis.window = { addEventListener: (type, fn) => { if (type === 'DOMContentLoaded') onLoaded = fn; } };
  globalThis.document = {
    querySelector: (selector) => elements[selector] || null,
    querySelectorAll: () => [],
    activeElement: null,
    body: {},
  };
  Object.values(ipc).forEach((fn) => fn.mockClear());
  toast.showToast.mockClear();
  steam.ensureSteamReady.mockClear();
  cutOff.confirmCutOffDemos.mockClear();
  ensureDemoFiles = vi.fn(() => Promise.resolve(true));
  offerLocalCopies = vi.fn(() => Promise.resolve(true));
  pane = await import('./detail_pane.js');
  pane.initDetailPane(() => [DEMO], null, null, { ensureDemoFiles, offerLocalCopies });
  onLoaded();
  pane.renderDetailView(DEMO, 0);
});

afterEach(() => {
  delete globalThis.window;
  delete globalThis.document;
});

/** Clicks Launch Preview and lets its awaits settle. */
async function click() {
  await elements['#btn-launch-preview'].listeners.click();
}

describe('Launch Preview of a demo damaged before its map starts', () => {
  const damaged = { ...DEMO, name: 'cut.dem', damage: {}, signon_maps: [] };
  const NOT_PLAYED = "cut.dem is damaged before its map starts, so the game can't load it.";

  it('says why and starts nothing', async () => {
    pane.renderDetailView(damaged, 0);
    await click();
    expect(toast.showToast.mock.calls).toEqual([[NOT_PLAYED, 'error']]);
    [ipc.previewHookDllMissing, ensureDemoFiles, offerLocalCopies, ipc.launchDemoPreview].forEach((fn) => expect(fn).not.toHaveBeenCalled());
    expect(elements['#btn-launch-preview'].disabled).toBe(false);
  });
});

describe('Launch Preview when Repair first stops it (#2618)', () => {
  it('says why and starts nothing', async () => {
    const cut = { go: false, elsewhere: ['a.dem'] };
    cutOff.confirmCutOffDemos.mockResolvedValueOnce(cut);
    cutOff.cutOffStopLine.mockReturnValueOnce('Not launched: why');
    await click();
    expect(cutOff.cutOffStopLine).toHaveBeenCalledWith(cut, true);
    expect(toast.showToast.mock.calls).toEqual([['Not launched: why', 'error']]);
    expect(ipc.launchDemoPreview).not.toHaveBeenCalled();
    expect(elements['#btn-launch-preview'].disabled).toBe(false);
  });
});

describe('Launch Preview without the hook DLL (#2409)', () => {
  it('is refused before the demo file check, the Google Drive question and Repair first', async () => {
    ipc.previewHookDllMissing.mockResolvedValue(TEXT);
    await click();
    expect(ipc.previewHookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', null);
    expect(ensureDemoFiles).not.toHaveBeenCalled();
    expect(offerLocalCopies).not.toHaveBeenCalled();
    expect(cutOff.confirmCutOffDemos).not.toHaveBeenCalled();
    expect(steam.ensureSteamReady).not.toHaveBeenCalled();
    expect(ipc.launchDemoPreview).not.toHaveBeenCalled();
    expect(toast.showToast).toHaveBeenCalledWith(`Preview failed: ${TEXT}`, 'error');
    expect(elements['#btn-launch-preview'].disabled).toBe(false);
  });

  it('gives the keyboard focus back to the button after the refusal', async () => {
    ipc.previewHookDllMissing.mockResolvedValue(TEXT);
    const button = elements['#btn-launch-preview'];
    button.focus = vi.fn(() => expect(button.disabled).toBe(false));
    globalThis.document.activeElement = globalThis.document.body;
    await click();
    expect(button.focus).toHaveBeenCalledTimes(1);
  });

  it('goes on to the Google Drive question and the preview when the hook DLL is found', async () => {
    ipc.previewHookDllMissing.mockResolvedValue(null);
    await click();
    expect(ensureDemoFiles).toHaveBeenCalledWith([DEMO]);
    expect(offerLocalCopies).toHaveBeenCalledWith([DEMO]);
    expect(ipc.launchDemoPreview).toHaveBeenCalledTimes(1);
  });

  it('previews the demo that was open at the click', async () => {
    const other = { name: 'b.dem', path: 'G:/My Drive/demos/b.dem', streaks: [{ selected: true, kills: [{ tick: 2 }] }] };
    let release;
    ipc.previewHookDllMissing.mockReturnValue(new Promise((resolve) => { release = resolve; }));
    const clicked = click();
    pane.renderDetailView(other, 1);
    release(null);
    await clicked;
    expect(ensureDemoFiles).toHaveBeenCalledWith([DEMO]);
    expect(offerLocalCopies).toHaveBeenCalledWith([DEMO]);
    expect(ipc.launchDemoPreview).toHaveBeenCalledTimes(1);
    const streaks = ipc.launchDemoPreview.mock.calls[0][2];
    expect(streaks).toContain(DEMO.streaks[0]);
    expect(streaks).not.toContain(other.streaks[0]);
  });
});
