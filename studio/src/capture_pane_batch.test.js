// The Capture page through a batch, on a page faked down to its footer: what
// reaches the highlights, the Cancel button and the close question while the
// batch runs. Tauri's calls and events are faked; everything else is real.
import { beforeEach, describe, expect, it, vi } from 'vitest';

const ipc = vi.hoisted(() => ({ handlers: {}, answers: {}, calls: [] }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name, handler) => { (ipc.handlers[name] ||= []).push(handler); return () => {}; },
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (name, args) => { ipc.calls.push([name, args]); return ipc.answers[name]?.(args); },
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./steam_guard.js', () => ({ ensureSteamReady: async () => true }));

function element(props = {}) {
  const listeners = {};
  return {
    value: '', disabled: false, checked: false, textContent: '', innerHTML: '', title: '', hidden: false, style: {}, dataset: {}, options: [],
    classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
    addEventListener: (type, fn) => { (listeners[type] ||= []).push(fn); },
    click: () => Promise.all((listeners.click || []).map((fn) => fn({}))),
    querySelector: () => null, querySelectorAll: () => [], closest: () => null, append() {}, appendChild() {}, replaceChildren() {},
    setAttribute() {}, removeAttribute() {}, ...props,
  };
}
const page = {
  '#hlae-path-input': element({ value: 'C:\\HLAE\\hlae.exe' }),
  '#hl-path-input': element({ value: 'C:\\Games\\hl.exe' }),
  '#start-capture-btn': element(),
  '#cancel-batch-btn': element({ disabled: true }),
  '#batch-status': element(),
  '#init-commands-list': element(),
  '#custom-commands-list': element(),
};
globalThis.document = {
  querySelector: (selector) => page[selector] ?? null, querySelectorAll: () => [], getElementById: () => null, createElement: () => element(),
  addEventListener() {}, dispatchEvent() {}, body: element(),
};
globalThis.window = { addEventListener() {} };

const { initCaptureUI, isCaptureBusy, isCaptureCancelled, isCaptureRunning } = await import('./capture_pane.js');
const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { createQueueScan } = await import('./queue_scan.js');
const { streakUid } = await import('./take_index.js');

const send = async (name, payload) => { for (const handler of ipc.handlers[name] || []) await handler({ payload }); };
const highlight = (more = {}) => ({
  player_index: 1, target_player: 'Maverick', start_index: 0, end_index: 1, start_tick: 9000, end_tick: 9300, kill_count: 2,
  kills: [[9000, 90, 'K98'], [9300, 93, 'BAR']], status: 'Pending', ...more,
});
let demos = [];
let takeIndex = {};
const DEMO = 'C:\\demos\\two_maps.dem';
initCaptureUI(
  () => ({ targetDrives: ['D:\\takes'], currentScannedDemos: demos, projectPath: 'C:\\projects\\a.dodstudio' }),
  () => {}, () => {}, () => takeIndex, () => {}, async () => true,
);
const { [ '#start-capture-btn' ]: start, [ '#cancel-batch-btn' ]: cancel } = page;
const sessionOf = () => ipc.calls.findLast(([name]) => name === 'start_capture_batch')[1].payload.session_id;

/** Presses Start with `streak` ticked in the queue's one demo, and has the game report. */
async function startBatch(streak = highlight({ selected: true })) {
  demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [streak] }];
  await start.click();
  expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(true);
  await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing' });
}

async function endBatch() {
  const session = sessionOf();
  await send('capture_status', { running: false, status: 'Done', clips_captured: 1, clips_total: 1 });
  await send('capture_takes_verified', {
    session_id: session, captured_count: 1, renderable_count: 1, total_count: 1, capture_fps: 120,
    blocks: [{ take_key: `${session}/chain_01_b0`, source_streak_indices: [0], captured: true, renderable: true }],
  });
}

beforeEach(async () => {
  await send('capture_status', { running: false, cancelled: true });
  ipc.calls = [];
  takeIndex = {};
  ipc.answers = {
    calculate_export_pool_space: () => 500e9, diagnose_capture_output_paths: () => [], check_engine_processes: () => false,
  };
});

describe('a demo whose row was swapped while its batch ran', () => {
  it('split: the take marks the highlight on the piece, and unticks it', async () => {
    const PIECE = 'C:\\demos\\two_maps_map1.dem';
    await startBatch();
    ipc.answers.split_demo_auto = () => ({ written: [{ path: PIECE, index: 0 }], already: [], left_out: [], cut_short: [] });
    const split = createQueueSplit({
      getDemos: () => demos, removeDemo: (demo) => { demos = demos.filter((d) => d !== demo); },
      scan: async () => { demos.push({ path: PIECE, name: 'two_maps_map1.dem', map_name: 'dod_anzio', streaks: [highlight()] }); },
      getTakeIndex: () => takeIndex, refreshQueue() {}, pickedDemosPresent: async () => true,
    });
    expect(await split.splitQueuedDemo(demos[0])).toBe(true);
    await endBatch();
    const [now] = demos[0].streaks;
    expect(demos[0].path).toBe(PIECE);
    expect(now.status).toBe('Captured');
    expect(now.selected).toBe(false);
    expect(Object.values(takeIndex)).toEqual([[streakUid(PIECE, now)]]);
  });

  it('repaired: the take marks the highlight in the repaired copy, and unticks it', async () => {
    const COPY = 'C:\\demos\\two_maps_repaired.dem';
    await startBatch();
    ipc.answers.repair_demo_cmd = () => ({ verdict: 'repaired', written: COPY, percent_kept: 99.9, holes: [], stall_updates: 1 });
    const repair = createQueueRepair({
      getDemos: () => demos, removeDemo: (demo) => { demos = demos.filter((d) => d !== demo); },
      scan: async () => { demos.push({ path: COPY, name: 'two_maps_repaired.dem', map_name: 'dod_anzio', streaks: [highlight()] }); },
      getTakeIndex: () => takeIndex, refreshQueue() {}, renderQueue() {},
    });
    expect(await repair.repairQueuedDemo(demos[0])).toBe(demos[0]);
    await endBatch();
    expect(demos[0].path).toBe(COPY);
    expect(demos[0].streaks[0]).toMatchObject({ status: 'Captured', selected: false });
  });

  it('scanned again: the take marks the new highlight, found under another id too', async () => {
    await startBatch();
    // A newer Studio's scan has the life's last kill as well.
    const fresh = highlight({ status: undefined, end_index: 2, end_tick: 9600, kill_count: 3, kills: [...highlight().kills, [9600, 96, 'BAR']] });
    ipc.answers.scan_directory = () => ({ demos: [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [fresh] }], unchanged: 0 });
    const queue = createQueueScan({
      getDemos: () => demos, setSelectedDemoIdx() {}, selectDemoAndRenderDetail() {}, updateDemoFooter() {}, markProjectDirty() {},
      readScanWorkers: () => 1, offerIdenticalCopies() {}, persistAppSettings() {}, getTakeIndex: () => takeIndex,
    });
    expect(await queue.triggerAutoScan([DEMO])).toBe(true);
    expect(demos[0].streaks[0]).toBe(fresh);
    await endBatch();
    expect(fresh.status).toBe('Captured');
    expect(fresh.selected).toBe(false);
    expect(Object.values(takeIndex)).toEqual([[streakUid(DEMO, fresh)]]);
  });

  it('left alone: the take marks the highlight it was sent for', async () => {
    const own = highlight({ selected: true });
    await startBatch(own);
    await endBatch();
    expect(own).toMatchObject({ status: 'Captured', selected: false });
  });
});

describe('a Start refused because a batch runs', () => {
  it('leaves that batch its Cancel button and its close question', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    // The other batch reports as this one is being sent.
    ipc.answers.start_capture_batch = async () => {
      await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 5, status: 'Capturing' });
      throw new Error('A capture batch is already running.');
    };
    await start.click();
    expect(cancel.disabled).toBe(false);
    expect(isCaptureRunning()).toBe(true);
    expect(start.disabled).toBe(true);
  });

  it('brings Start back and takes Cancel away when no batch runs', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    ipc.answers.start_capture_batch = async () => { throw new Error('No streaks.'); };
    await start.click();
    await vi.waitFor(() => expect(start.disabled).toBe(false));
    expect(cancel.disabled).toBe(true);
    expect(isCaptureBusy()).toBe(false);
  });
});

describe('Cancel Batch', () => {
  const answered = () => new Promise((resolve) => { setTimeout(resolve, 0); }); // the cancel's answer

  it('counts the batch as running, and cancelled, until the game has closed and its takes are checked', async () => {
    await startBatch();
    expect(isCaptureCancelled()).toBe(false);
    await cancel.click();
    await answered();
    expect(ipc.calls.some(([name]) => name === 'cancel_capture_batch')).toBe(true);
    expect([isCaptureRunning(), isCaptureCancelled()]).toEqual([true, true]);
    await send('capture_status', { running: false, cancelled: true });
    expect([isCaptureRunning(), isCaptureCancelled()]).toEqual([false, false]);
    await startBatch();
    expect([isCaptureRunning(), isCaptureCancelled()]).toEqual([true, false]);
  });

  it('is remembered when pressed before the batch has reported', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    await start.click();
    await cancel.click();
    await answered();
    await send('capture_status', { running: true, stage: 'preparing', index: 0, total: 0 });
    expect(isCaptureCancelled()).toBe(true);
  });

  it('is forgotten when the cancel itself failed, or the batch was refused after it', async () => {
    await startBatch();
    ipc.answers.cancel_capture_batch = async () => { throw new Error('no answer'); };
    await cancel.click();
    await answered();
    expect(isCaptureCancelled()).toBe(false);
    await send('capture_status', { running: false, cancelled: true });

    delete ipc.answers.cancel_capture_batch;
    ipc.answers.start_capture_batch = async () => { await cancel.click(); throw new Error('No streaks.'); };
    await start.click();
    await answered();
    delete ipc.answers.start_capture_batch;
    await startBatch();
    expect(isCaptureCancelled()).toBe(false);
  });
});
