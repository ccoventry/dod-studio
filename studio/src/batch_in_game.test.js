// A preview or a review sent to the game that captures a batch takes the
// batch's demo away, and the rest of its clips are lost.
import { beforeEach, describe, expect, it, vi } from 'vitest';

const state = vi.hoisted(() => ({ busy: false }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
const ipc = vi.hoisted(() => ({
  previewHookDllMissing: vi.fn(async () => null),
  reviewHookDllMissing: vi.fn(async () => null),
  launchDemoPreview: vi.fn(async () => []),
  sendPreviewToRunningGame: vi.fn(async () => ({ command: 'viewdemo "a"', copies: [] })),
  checkEngineProcesses: vi.fn(async () => true),
  checkRunningGame: vi.fn(async () => ({ state: 'match', pid: 7 })),
  startHighlightReview: vi.fn(async () => ({ count: 1, launched: false })),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./ipc_bridge.js', async (original) => ({ ...(await original()), ...ipc }));
vi.mock('./capture_pane.js', async (original) => ({ ...(await original()), isCaptureBusy: () => state.busy }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
const steam = vi.hoisted(() => ({ ensureSteamReady: vi.fn(async () => true) }));
vi.mock('./steam_guard.js', () => steam);
vi.mock('./analyzer_pane.js', () => ({ openAnalyzerDemo: vi.fn() }));
vi.mock('./nav.js', () => ({ switchNavTab: vi.fn() }));
const guard = vi.hoisted(() => ({ closeGameWithOtherSettings: vi.fn(async () => true) }));
vi.mock('./running_game_guard.js', () => guard);
vi.mock('./copy_progress.js', () => ({
  previewIsStarting: () => false, toastPreviewCopies: vi.fn(), watchPreviewCopies: vi.fn(async () => () => {}), watchReviewCopies: async () => () => {},
}));
vi.mock('./engine_build_warning.js', () => ({ warnUnsupportedEngineBuild: vi.fn() }));
vi.mock('./camera_data.js', () => ({ confirmNoCameraData: vi.fn(async () => true) }));
vi.mock('./missing_wads.js', () => ({ confirmMissingWads: vi.fn(async () => true), leaveOutOfReview: async () => new Set() }));
vi.mock('./cut_off_demos.js', () => ({ confirmCutOffDemos: vi.fn(async () => ({ go: true })), cutOffStopLine: () => '', demoToPreview: (d) => d }));

const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

const element = (value = '') => {
  const listeners = {};
  return { value, disabled: false, style: {}, focus() {}, addEventListener: (type, fn) => { listeners[type] = fn; }, listeners };
};
const DEMO = {
  local_player_index: 1, name: 'b.dem', path: 'C:/demos/b.dem',
  streaks: [{ selected: true, player_index: 1, kills: [[10, 1, 'K98']], viewdemo_times: [10] }],
};

let elements;
let review;
/** Has the backend say at the start whether a batch may still run in the game. */
async function start({ waiting }) {
  const { createBatchCatchUp } = await import('./batch_catch_up.js');
  await createBatchCatchUp({
    getDemos: () => [DEMO], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange() {}, resume: { offer: vi.fn() },
    io: { catchUp: async () => ({ batches: [], waiting_for_game: waiting }), listen: async () => () => {}, toast: vi.fn() },
  }).start();
}

beforeEach(async () => {
  vi.resetModules();
  state.busy = false;
  Object.values(ipc).forEach((fn) => fn.mockClear());
  showToast.mockClear();
  steam.ensureSteamReady.mockReset().mockResolvedValue(true);
  ipc.checkEngineProcesses.mockResolvedValue(true);
  ipc.checkRunningGame.mockResolvedValue({ state: 'match', pid: 7 });
  guard.closeGameWithOtherSettings.mockReset().mockResolvedValue(true);
  elements = {
    '#btn-launch-preview': element(), '#review-highlights-btn': element(),
    '#hlae-path-input': element('C:/HLAE/HLAE.exe'), '#hl-path-input': element('C:/Game/hl.exe'),
  };
  let onLoaded;
  globalThis.window = { addEventListener: (type, fn) => { if (type === 'DOMContentLoaded') onLoaded = fn; } };
  globalThis.document = {
    querySelector: (selector) => elements[selector] || null, querySelectorAll: () => [], addEventListener() {}, activeElement: null, body: {},
  };
  const pane = await import('./detail_pane.js');
  const { initReviewMode } = await import('./review_mode.js');
  review = initReviewMode({
    getDemos: () => [DEMO], getCheckedPaths: () => [DEMO.path], getShownPaths: () => [DEMO.path], onChanged() {}, getGamePath: () => '',
  });
  pane.initDetailPane(() => [DEMO], null, null, {
    ensureDemoFiles: async () => true, offerLocalCopies: async () => true, refusePreview: review.refusePreview,
  });
  onLoaded?.();
  pane.renderDetailView(DEMO, 0);
});
const preview = () => elements['#btn-launch-preview'].listeners.click();
const toasts = () => showToast.mock.calls.map(([text]) => text);

describe('with a batch in the game from before Studio closed', () => {
  beforeEach(() => start({ waiting: true }));

  it('Launch Preview leaves the game alone and says why', async () => {
    await preview();
    expect(ipc.sendPreviewToRunningGame).not.toHaveBeenCalled();
    expect(ipc.launchDemoPreview).not.toHaveBeenCalled();
    expect(toasts()).toEqual([STRINGS.BATCH_IN_GAME.preview.STILL_RUNNING_IN_GAME]);
  });

  it('Review leaves the game alone and says why', async () => {
    const why = await review.startReview([DEMO.path], { covers: 'all' });
    expect(why).toBe(STRINGS.BATCH_IN_GAME.review.STILL_RUNNING_IN_GAME);
    expect(ipc.startHighlightReview).not.toHaveBeenCalled();
    expect(toasts()).toEqual([why]);
  });
});

describe('with this Studio running a batch', () => {
  it('neither starts', async () => {
    await start({ waiting: false });
    state.busy = true;
    await preview();
    await review.startReview([DEMO.path], { covers: 'all' });
    expect(ipc.sendPreviewToRunningGame).not.toHaveBeenCalled();
    expect(ipc.startHighlightReview).not.toHaveBeenCalled();
    expect(toasts()).toEqual([STRINGS.BATCH_IN_GAME.preview.CAPTURE_RUNNING, STRINGS.BATCH_IN_GAME.review.CAPTURE_RUNNING]);
  });

  it('a preview whose questions outlasted the batch\'s start is not sent', async () => {
    await start({ waiting: false });
    guard.closeGameWithOtherSettings.mockImplementation(async () => { state.busy = true; return true; });
    await preview();
    expect(ipc.sendPreviewToRunningGame).not.toHaveBeenCalled();
    expect(toasts()).toEqual([STRINGS.BATCH_IN_GAME.preview.CAPTURE_RUNNING]);
  });

  it('nothing starts when a batch does during the wait for Steam', async () => {
    await start({ waiting: false });
    ipc.checkEngineProcesses.mockResolvedValue(false);
    ipc.checkRunningGame.mockResolvedValue({ state: 'none' });
    const startsBatch = async () => { state.busy = true; return true; };
    steam.ensureSteamReady.mockImplementation(startsBatch);
    await preview();
    expect(ipc.launchDemoPreview).not.toHaveBeenCalled();
    state.busy = false;
    const why = await review.startReview([DEMO.path], { covers: 'all' });
    expect(steam.ensureSteamReady).toHaveBeenCalledTimes(2);
    expect(why).toBe(STRINGS.BATCH_IN_GAME.review.CAPTURE_RUNNING);
    expect(ipc.startHighlightReview).not.toHaveBeenCalled();
  });
});

it('with no batch the preview goes to the game', async () => {
  await start({ waiting: false });
  await preview();
  expect(ipc.sendPreviewToRunningGame).toHaveBeenCalledTimes(1);
});
