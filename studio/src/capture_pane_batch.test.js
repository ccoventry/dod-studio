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
const steam = vi.hoisted(() => ({ signIn: async () => {} }));
vi.mock('./steam_guard.js', () => ({ ensureSteamReady: async () => { await steam.signIn(); return true; } }));
vi.mock('./cut_off_demos.js', async (original) => {
  const real = await original();
  return { ...real, confirmCutOffDemos: vi.fn(real.confirmCutOffDemos) };
});

function element(props = {}) {
  const listeners = {};
  return {
    value: '', disabled: false, checked: false, textContent: '', innerHTML: '', title: '', hidden: false, style: {}, dataset: {}, options: [],
    classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
    addEventListener: (type, fn) => { (listeners[type] ||= []).push(fn); },
    click: () => Promise.all((listeners.click || []).map((fn) => fn({}))),
    querySelector: () => null, querySelectorAll: () => [], closest: () => null, append() {}, appendChild() {}, replaceChildren() {}, insertAdjacentElement() {},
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

const { initCaptureUI, captureOne, isCaptureBusy, isCaptureCancelled, isCaptureRunning, markClipCaptured } = await import('./capture_pane.js');
const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { createQueueScan } = await import('./queue_scan.js');
const { createProjectDemos } = await import('./project_demos.js');
const { setCuration, streakUid } = await import('./take_index.js');
const { refreshLaunchGuard } = await import('./capture_pane.js');
const { SILENT_MS } = await import('./batch_cancel.js');
const { createWatchInGame } = await import('./watch_in_game.js');
const { TRY_EVENT } = await import('./watch_in_game_logic.js');
const { createObsCaptureTest } = await import('./obs_capture_test.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');
const { confirmCutOffDemos, cutOffStopLine } = await import('./cut_off_demos.js');

const send = async (name, payload) => { for (const handler of ipc.handlers[name] || []) await handler({ payload }); };
const highlight = (more = {}) => ({
  player_index: 1, target_player: 'Maverick', start_index: 0, end_index: 1, start_tick: 9000, end_tick: 9300, kill_count: 2,
  kills: [[9000, 90, 'K98'], [9300, 93, 'BAR']], status: 'Pending', ...more,
});
let demos = [];
let takeIndex = {};
let projectPath = 'C:\\projects\\a.dodstudio';
let projectCount = 1;
const demosCheck = { during: async () => {} };
const DEMO = 'C:\\demos\\two_maps.dem';
initCaptureUI(
  () => ({ targetDrives: ['D:\\takes'], currentScannedDemos: demos, projectPath, projectCount }),
  () => {}, () => {}, () => takeIndex, () => {}, async () => { await demosCheck.during(); return true; },
);
const { [ '#start-capture-btn' ]: start, [ '#cancel-batch-btn' ]: cancel } = page;
const sentPayload = () => ipc.calls.findLast(([name]) => name === 'start_capture_batch')[1].payload;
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
  projectPath = 'C:\\projects\\a.dodstudio';
  steam.signIn = async () => {};
  demosCheck.during = async () => {};
  ipc.answers = {
    calculate_export_pool_space: () => 500e9, diagnose_capture_output_paths: () => [], check_engine_processes: () => false,
  };
});

describe('a demo whose row was swapped while its batch ran', () => {
  const PIECE = 'C:\\demos\\two_maps_map1.dem';
  /** Presses Split on the queue's one demo; `scanned` runs before its piece is in the queue. */
  function splitDemo(scanned = async () => {}, piece = {}) {
    ipc.answers.split_demo_auto = () => ({ written: [{ path: PIECE, index: 0 }], already: [], left_out: [], cut_short: [] });
    return createQueueSplit({
      getDemos: () => demos, removeDemo: (demo) => { demos = demos.filter((d) => d !== demo); },
      scan: async (_paths, { onAdded }) => {
        await scanned();
        if (demos.some((d) => d.path === PIECE)) return { ok: true, cancelled: false, added: [] };
        demos.push({ path: PIECE, name: 'two_maps_map1.dem', map_name: 'dod_anzio', streaks: [highlight({ status: undefined, ...piece })] });
        onAdded([PIECE]);
        return { ok: true, cancelled: false, added: [PIECE] };
      },
      getTakeIndex: () => takeIndex, refreshQueue() {}, pickedDemosPresent: async () => true,
    }).splitQueuedDemo(demos[0]);
  }
  /** The piece's highlight is the one captured: marked, unticked, and its take recorded under its id. */
  function expectPieceCaptured() {
    const [now] = demos[0].streaks;
    expect(demos[0].path).toBe(PIECE);
    expect(now).toMatchObject({ status: 'Captured', selected: false });
    expect(Object.values(takeIndex)).toEqual([[streakUid(PIECE, now)]]);
  }

  /** Adds the queue's demo again, whose scan now has `fresh`. */
  function scanAgain(fresh) {
    ipc.answers.scan_directory = () => ({ demos: [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [fresh] }], unchanged: 0 });
    return createQueueScan({
      getDemos: () => demos, setSelectedDemoIdx() {}, selectDemoAndRenderDetail() {}, updateDemoFooter() {}, markProjectDirty() {},
      readScanWorkers: () => 1, offerIdenticalCopies() {}, persistAppSettings() {}, getTakeIndex: () => takeIndex,
    }).triggerAutoScan([DEMO]);
  }

  it('split: the take marks the highlight on the piece, and unticks it', async () => {
    await startBatch();
    expect(await splitDemo()).toBe(true);
    await endBatch();
    expectPieceCaptured();
  });

  it('split while Start still checks the demos: the piece is captured, once', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: DEMO })] }];
    ipc.answers.capture_hook_dll_missing = async () => { await splitDemo(); return null; };
    await start.click();
    expect(sentPayload().streak_uids).toEqual([streakUid(PIECE, demos[0].streaks[0])]);
  });

  it('split while Start checks that the demos are there: the questions are about the piece', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: DEMO })] }];
    demosCheck.during = () => splitDemo();
    confirmCutOffDemos.mockClear();
    await start.click();
    expect(confirmCutOffDemos.mock.calls[0][0]).toEqual([PIECE]);
  });

  it('split while the question on cut-off demos is open: the take marks the highlight on the piece', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: DEMO })] }];
    confirmCutOffDemos.mockImplementationOnce(async () => { await splitDemo(); return { go: true, repaired: new Map() }; });
    await start.click();
    await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing' });
    await endBatch();
    expectPieceCaptured();
  });

  it('split or repaired while the question on cut-off demos is open, into a row that was there before: captured', async () => {
    const OTHER = 'C:\\demos\\other.dem';
    const demoAt = (path, selected) => ({ path, name: path, map_name: 'dod_anzio', streaks: [highlight({ selected, source_demo: path, status: undefined })] });
    for (const [way, others] of [['split', []], ['split', [OTHER]], ['repair', [OTHER]]]) {
      demos = [demoAt(DEMO, true), demoAt(PIECE, false), ...others.map((path) => demoAt(path, true))];
      confirmCutOffDemos.mockImplementationOnce(async () => {
        const [old, piece] = demos;
        await splitDemo();
        // Its scan finds the row that is there already.
        expect(demos).toContain(piece);
        return way === 'split' ? { go: true, repaired: new Map() } : { go: true, tried: true, repaired: new Map([[old.path, piece]]) };
      });
      showToast.mockClear();
      await start.click();
      expect(sentPayload()?.streaks.map((s) => s.source_demo).sort()).toEqual([PIECE, ...others].sort());
      expect(showToast.mock.calls.flat().join()).not.toContain('Not captured');
      await send('capture_status', { running: false, cancelled: true });
      ipc.calls = [];
    }
  });

  it('split while Steam signs in: the file that was checked is captured, and the piece marked', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: DEMO })] }];
    steam.signIn = splitDemo;
    await start.click();
    expect(sentPayload().streaks.map((s) => s.source_demo)).toEqual([DEMO]);
    // A start of Studio after the batch finds the row by its id.
    expect(sentPayload().streak_uids).toEqual([streakUid(PIECE, demos[0].streaks[0])]);
    await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing' });
    await endBatch();
    expectPieceCaptured();
  });

  it('split while Steam signs in and then given another Kill Range: the row says the range that was captured', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: DEMO })] }];
    steam.signIn = async () => { await splitDemo(); demos[0].streaks[0].start_index = 1; };
    await start.click();
    expect(sentPayload().streaks[0].start_index).toBe(0);
    await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing' });
    await endBatch();
    expect(demos[0].streaks[0].capturedRange).toEqual({ start: 0, end: 1 });
  });

  it('split while Steam signs in and then widened to every kill: the row keeps that, and says what was captured', async () => {
    const life = { kills: [[9000, 90, 'K98'], [9300, 93, 'BAR'], [9600, 96, 'BAR']] };
    const queued = { path: PIECE, name: 'two_maps_map1.dem', map_name: 'dod_anzio' };
    for (const [before, after, more = []] of [
      [{ end_index: 1 }, { end_index: 2 }], [{ start_index: 1, end_index: 2 }, { start_index: 0 }],
      // Onto a piece that was there already, with a note of its own.
      [{ end_index: 1 }, { end_index: 2 }, [{ ...queued, streaks: [highlight({ status: undefined, ...life, end_index: 2, notes: 'mine' })] }]],
    ]) {
      demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: DEMO, ...life, ...before })] }, ...more];
      steam.signIn = async () => { await splitDemo(undefined, { ...life, end_index: 2 }); Object.assign(demos[0].streaks[0], after); };
      await start.click();
      await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing' });
      await endBatch();
      expect(demos[0].streaks[0]).toMatchObject({ status: 'Captured', start_index: 0, end_index: 2, capturedRange: { start: before.start_index ?? 0, end: before.end_index } });
      ipc.calls = [];
    }
  });

  it('split still scanning when the batch ends: the piece comes out Captured and unticked', async () => {
    await startBatch();
    await splitDemo(endBatch);
    expectPieceCaptured();
  });

  it('split: a highlight unticked meanwhile, with no other work on it, is still marked', async () => {
    const own = highlight({ selected: true, status: undefined });
    await startBatch(own);
    own.selected = false;
    await splitDemo();
    await endBatch();
    expect(demos[0].streaks[0].status).toBe('Captured');
    expect(Object.values(takeIndex)).toEqual([[streakUid(PIECE, demos[0].streaks[0])]]);
  });

  it('pointed at another file and then split: the take marks the highlight on the piece', async () => {
    await startBatch();
    const [demo] = demos;
    createProjectDemos({ getDemos: () => demos, getTakeIndex: () => takeIndex, refreshQueue() {}, renameDemoPath() {} })
      .useLocalCopies([{ demo, from: DEMO, to: 'C:\\moved\\two_maps.dem' }]);
    expect(demo.path).toBe('C:\\moved\\two_maps.dem');
    await splitDemo();
    await endBatch();
    expectPieceCaptured();
  });

  it('split, then a clip is ready (Render While Capturing): the take is recorded under the id on the piece', async () => {
    await startBatch();
    await splitDemo();
    markClipCaptured({ session_id: sessionOf(), take_key: 's/chain_01_b0', source_streak_indices: [0] });
    const [now] = demos[0].streaks;
    expect(now.status).toBe('Captured');
    expect(takeIndex['s/chain_01_b0']).toEqual([streakUid(PIECE, now)]);
  });

  it('repaired: the take marks the highlight in the repaired copy, and unticks it', async () => {
    const COPY = 'C:\\demos\\two_maps_repaired.dem';
    await startBatch();
    ipc.answers.repair_demo_cmd = () => ({ verdict: 'repaired', written: COPY, percent_kept: 99.9, holes: [], stall_updates: 1 });
    const repair = createQueueRepair({
      getDemos: () => demos, removeDemo: (demo) => { demos = demos.filter((d) => d !== demo); },
      scan: async (_paths, { onAdded }) => {
        demos.push({ path: COPY, name: 'two_maps_repaired.dem', map_name: 'dod_anzio', streaks: [highlight()] });
        onAdded([COPY]);
        return { ok: true, cancelled: false, added: [COPY] };
      },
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
    expect(await scanAgain(fresh)).toBe(true);
    expect(demos[0].streaks[0]).toBe(fresh);
    await endBatch();
    expect(fresh.status).toBe('Captured');
    expect(fresh.selected).toBe(false);
    expect(Object.values(takeIndex)).toEqual([[streakUid(DEMO, fresh)]]);
  });

  it('scanned again with the highlight unticked and no other work on it: the take still marks it', async () => {
    const own = highlight({ selected: true, status: undefined });
    await startBatch(own);
    own.selected = false;
    const fresh = highlight({ status: undefined, end_index: 2, end_tick: 9600, kill_count: 3, kills: [...highlight().kills, [9600, 96, 'BAR']] });
    await scanAgain(fresh);
    await endBatch();
    expect(fresh.status).toBe('Captured');
  });

  it('taken out and added again: the take marks the highlight that has its id', async () => {
    await startBatch();
    demos = [{ ...demos[0], streaks: [highlight({ status: undefined })] }];
    await endBatch();
    expect(demos[0].streaks[0].status).toBe('Captured');
  });

  it.each([
    ['the batch ends', endBatch],
    ['a clip is ready', () => markClipCaptured({ session_id: sessionOf(), take_key: 's/chain_01_b0', source_streak_indices: [0] })],
  ])('pointed at another file, then %s: the take is recorded under the id it has there', async (_name, report) => {
    const own = highlight({ selected: true });
    await startBatch(own);
    demos[0].path = 'C:\\moved\\two_maps.dem';
    own.uid = undefined;
    await report();
    expect(own.status).toBe('Captured');
    expect(Object.values(takeIndex)).toEqual([[streakUid(demos[0].path, own)]]);
    expect(Object.values(takeIndex)[0][0]).toMatch(/^C:\\moved\\/);
  });

  it('left alone: the take marks the highlight it was sent for', async () => {
    const own = highlight({ selected: true });
    await startBatch(own);
    await endBatch();
    expect(own).toMatchObject({ status: 'Captured', selected: false });
  });
});

describe('what is taken back while Steam signs in', () => {
  const OTHER = 'C:\\demos\\other.dem';
  const demoAt = (path) => ({ path, name: path, map_name: 'dod_anzio', streaks: [highlight({ selected: true, source_demo: path })] });
  const two = () => {
    demos = [DEMO, OTHER].map(demoAt);
    return demos.map((demo) => demo.streaks[0]);
  };

  it('is not captured: unticked, marked Skip, or its demo taken out of the project', async () => {
    for (const takeBack of [
      ([first]) => { first.selected = false; },
      ([first]) => setCuration(first, 'Skip'),
      () => { demos.splice(0, 1); },
    ]) {
      const streaks = two();
      steam.signIn = async () => takeBack(streaks);
      await start.click();
      expect(sentPayload().streaks).toEqual([streaks[1]]);
      expect(sentPayload().streak_uids).toEqual([streakUid(OTHER, streaks[1])]);
      // The report's first highlight is the one left.
      await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing' });
      await endBatch();
      expect(streaks.map((s) => s.status)).toEqual(['Pending', 'Captured']);
    }
  });

  it('starts nothing when none is left, and says so', async () => {
    const streaks = two();
    steam.signIn = async () => streaks.forEach((s) => { s.selected = false; });
    await start.click();
    expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(false);
    expect(page['#batch-status'].textContent).toContain('No highlights selected');
    expect(isCaptureBusy()).toBe(false);
  });

  it('is left out under another project name too, and of the question on map versions', async () => {
    const streaks = two();
    const THIRD = 'C:\\demos\\third.dem';
    demos.push(demoAt(THIRD));
    steam.signIn = async () => { projectPath = 'C:\\projects\\renamed.dodstudio'; streaks[0].selected = false; };
    await start.click();
    expect(sentPayload().streak_uids).toEqual(demos.slice(1).map((demo) => streakUid(demo.path, demo.streaks[0])));
    expect(ipc.calls.findLast(([name]) => name === 'plan_map_builds')[1]).toMatchObject({ demoPaths: [OTHER, THIRD] });
  });

  it('is left out when the project gets another name and a demo leaves it meanwhile', async () => {
    for (const before of [null, 'C:\\projects\\a.dodstudio']) {
      projectPath = before;
      const [, second] = two();
      demos.push({ path: 'C:\\demos\\third.dem', name: 'third.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] });
      const third = demos[2].streaks[0];
      steam.signIn = async () => {
        demos = demos.slice(1); // as queue_state.js's remove: a new list
        second.selected = false;
        projectPath = 'C:\\projects\\named.dodstudio';
      };
      await start.click();
      expect(sentPayload()).toMatchObject({ streaks: [third], project_path: projectPath });
      await send('capture_status', { running: false, cancelled: true });
    }
  });

  it('is left out when every demo of the project was split and the project saved under a new name', async () => {
    projectPath = null;
    const [kept, dropped] = [highlight({ selected: true }), highlight({ selected: true, kills: [[500, 5, 'K98'], [600, 6, 'K98']] })];
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [kept, dropped] }];
    steam.signIn = async () => {
      demos = [{ ...demos[0] }];
      dropped.selected = false;
      projectPath = 'C:\\projects\\named.dodstudio';
    };
    await start.click();
    expect(sentPayload()).toMatchObject({ streaks: [kept], project_path: projectPath });
  });

  it('is left out of the question on map versions of an open game too', async () => {
    const [first, second] = two();
    ipc.answers.check_engine_processes = () => true;
    ipc.answers.running_game_for_batch = () => { first.selected = false; return 77; };
    await start.click();
    expect(ipc.calls.findLast(([name]) => name === 'open_game_map_warnings')[1]).toMatchObject({ demoPaths: [OTHER] });
    expect(sentPayload()).toMatchObject({ reuse_game_pid: 77, streaks: [second] });
  });

  it('a clip captured alone and marked Skip: says so, not to tick one', async () => {
    const [first] = two();
    steam.signIn = async () => setCuration(first, 'Skip');
    await captureOne(first);
    expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(false);
    expect(page['#batch-status'].textContent).toContain('marked Skip or taken out');
  });

  it('the last ticked demo, taken out while Start checks the demos or asks about them: says nothing is ticked', async () => {
    const takeOut = async () => { demos = demos.slice(1); };
    for (const when of ['check', 'question']) {
      two();
      demos.pop();
      demosCheck.during = when === 'check' ? takeOut : async () => {};
      if (when === 'question') confirmCutOffDemos.mockImplementationOnce(async () => { await takeOut(); return { go: true, repaired: new Map() }; });
      await start.click();
      expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(false);
      expect(page['#batch-status'].textContent).toContain('No highlights selected');
    }
  });

  it('with the cut-off question open: no batch of nothing is sent, and a demo ticked since is not taken unasked', async () => {
    const [first, second] = two();
    const THIRD = 'C:\\demos\\third.dem';
    demos.push(demoAt(THIRD));
    demos[2].streaks[0].selected = false;
    confirmCutOffDemos.mockImplementationOnce(async () => {
      demos[2].streaks[0].selected = true;
      demos = demos.slice(1);
      return { go: true, repaired: new Map() };
    });
    await start.click();
    expect(sentPayload().streaks).toEqual([second]);
    expect(showToast.mock.calls.flat().join()).toContain('Not captured: 1 demo ticked while');
    await send('capture_status', { running: false, cancelled: true });
    ipc.calls = [];
    steam.signIn = vi.fn();
    for (const [press, said] of [[() => start.click(), 'No highlights selected'], [() => captureOne(first), 'marked Skip or taken out']]) {
      const streaks = two();
      if (said.startsWith('marked')) streaks[0] = first;
      demos[0].streaks = [streaks[0]];
      confirmCutOffDemos.mockImplementationOnce(async () => {
        [...streaks, first].forEach((s) => { s.selected = false; s.curation = 'Skip'; });
        return { go: true, repaired: new Map() };
      });
      delete first.curation;
      await press();
      expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(false);
      expect(page['#batch-status'].textContent).toContain(said);
      expect(steam.signIn).not.toHaveBeenCalled();
    }
  });

  it('with that question open and a demo gone: another highlight of a demo asked about goes, and a batch with only ones ticked since says why not', async () => {
    const [, second] = two();
    const late = highlight({ selected: false, source_demo: OTHER, kills: [[9, 9, 'K98'], [10, 10, 'K98']] });
    demos[1].streaks.push(late);
    confirmCutOffDemos.mockImplementationOnce(async () => {
      Object.assign(second, { selected: false });
      late.selected = true;
      demos = demos.slice(1);
      return { go: true, repaired: new Map() };
    });
    await start.click();
    expect(sentPayload().streaks).toEqual([late]);
    await send('capture_status', { running: false, cancelled: true });
    ipc.calls = [];
    two();
    demos[1].streaks[0].selected = false;
    confirmCutOffDemos.mockImplementationOnce(async () => {
      demos[1].streaks[0].selected = true;
      demos = demos.slice(1);
      return { go: true, repaired: new Map() };
    });
    await start.click();
    expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(false);
    expect(page['#batch-status'].textContent).toContain('Not captured: 1 demo ticked while');
  });

  it('while the question on map versions is open is left out too, and a line in the log counts it', async () => {
    const streaks = two();
    ipc.answers.plan_map_builds = () => { streaks[0].selected = false; return []; };
    await start.click();
    expect(sentPayload().streaks).toEqual([streaks[1]]);
    expect(ipc.calls.filter(([name, args]) => name === 'log_frontend_event' && JSON.stringify(args).includes('1 highlight unticked'))).toHaveLength(1);
  });

  it('on a demo scanned again meanwhile is known by its new highlight', async () => {
    const [first, second] = two();
    steam.signIn = async () => { demos = [demoAt(DEMO), demos[1]]; };
    await start.click();
    expect(sentPayload().streaks).toEqual([first, second]);
    await send('capture_status', { running: false, cancelled: true });
    two();
    steam.signIn = async () => { demos = [demoAt(DEMO), demos[1]]; demos[0].streaks[0].selected = false; };
    await start.click();
    expect(sentPayload().streaks).toHaveLength(1);
  });

  it('is not another project opened meanwhile, by one never saved either', async () => {
    for (const [when, path] of [['checks', 'C:\\projects\\b.dodstudio'], ['steam', 'C:\\projects\\b.dodstudio'], ['steam', null]]) {
      const another = () => { demos = [demoAt(OTHER)]; projectPath = path; projectCount += 1; };
      projectPath = null;
      const streaks = two();
      if (when === 'checks') ipc.answers.capture_hook_dll_missing = async () => { another(); return null; };
      else { delete ipc.answers.capture_hook_dll_missing; steam.signIn = async () => another(); }
      await start.click();
      expect(sentPayload().streaks).toEqual(streaks);
      await send('capture_status', { running: false, cancelled: true });
    }
  });

  it('leaves a clip captured alone, which needs no tick, and a batch whose project was closed', async () => {
    const [first] = two();
    first.selected = false;
    await captureOne(first);
    expect(sentPayload().streaks).toEqual([first]);
    await send('capture_status', { running: false, cancelled: true });
    const streaks = two();
    steam.signIn = async () => { demos = []; projectPath = 'C:\\projects\\b.dodstudio'; projectCount += 1; };
    await start.click();
    expect(sentPayload().streaks).toEqual(streaks);
  });
});

it('a batch that ended has its marks settled once the project is saved, not before', async () => {
  const { projectLeft, projectSavedWith, watchProjectState } = await import('./batch_marks.js');
  projectLeft(); // the batches of the tests above
  ipc.calls = [];
  watchProjectState(() => ({ changes: 1, saved: false }));
  await startBatch();
  await endBatch();
  const settled = () => ipc.calls.filter(([name]) => name === 'batch_marks_saved').map(([, args]) => args.sessionIds);
  expect(demos[0].streaks[0].status).toBe('Captured');
  expect(settled()).toEqual([]);
  projectSavedWith(1);
  expect(settled()).toEqual([[sessionOf()]]);
});

it("a batch this page didn't send keeps its marks for the next start", async () => {
  const { watchProjectState } = await import('./batch_marks.js');
  watchProjectState(() => ({ changes: 0, saved: true })); // the blank queue of a page drawn again
  await send('capture_takes_verified', {
    session_id: 'session_of_another_page', captured_count: 1, renderable_count: 1, total_count: 1, capture_fps: 120,
    blocks: [{ take_key: 'session_of_another_page/chain_01_b0', source_streak_indices: [0], captured: true, renderable: true }],
  });
  expect(ipc.calls.filter(([name]) => name === 'batch_marks_saved')).toEqual([]);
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

describe('a Start that Repair first stops', () => {
  it('says why on the footer and sends nothing (#2618)', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    const cut = { go: false, tried: true, cancelled: false, repaired: new Map(), split: [], elsewhere: ['two_maps.dem'] };
    confirmCutOffDemos.mockResolvedValueOnce(cut);
    await start.click();
    expect(page['#batch-status'].textContent).toBe(cutOffStopLine(cut, false));
    expect(ipc.calls.some(([name]) => name === 'start_capture_batch')).toBe(false);
    await vi.waitFor(() => expect(start.disabled).toBe(false));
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

  it('keeps Start and Cancel off until the batch has ended, whatever it still reports', async () => {
    await startBatch();
    await cancel.click();
    await answered();
    expect([start.disabled, cancel.disabled]).toEqual([true, true]);
    await refreshLaunchGuard();
    expect(start.disabled).toBe(true);
    for (const stage of ['capturing', 'checking']) {
      await send('capture_status', { running: true, stage, index: 0, total: 1 });
      expect([start.disabled, cancel.disabled]).toEqual([true, true]);
    }
    demos[0].streaks[0].selected = true;
    await send('capture_status', { running: false, cancelled: true });
    await vi.waitFor(() => expect(start.disabled).toBe(false));
    await startBatch();
    expect(cancel.disabled).toBe(false);
  });

  it('gives Start back when the batch never says that it ended', async () => {
    await startBatch();
    vi.useFakeTimers();
    try {
      await cancel.click();
      await vi.advanceTimersByTimeAsync(SILENT_MS - 1);
      await send('capture_status', { running: true, stage: 'checking', index: 0, total: 1 });
      await vi.advanceTimersByTimeAsync(SILENT_MS - 1);
      expect([start.disabled, isCaptureBusy()]).toEqual([true, true]);
      await vi.advanceTimersByTimeAsync(1);
      expect([start.disabled, isCaptureBusy()]).toEqual([false, false]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('is sent again to a batch that had not claimed its start yet', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    await start.click();
    await cancel.click();
    await answered();
    const sent = () => ipc.calls.filter(([name]) => name === 'cancel_capture_batch').length;
    expect(sent()).toBe(1);
    await send('capture_status', { running: true, stage: 'preparing', index: 0, total: 0 });
    await send('capture_status', { running: true, stage: 'preparing', index: 0, total: 0 });
    expect(sent()).toBe(2);
  });

  /** Presses Start, then Cancel before the batch has reported. */
  async function cancelBeforeReport() {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    await start.click();
    await cancel.click();
    await answered();
  }

  it('pressed before the batch has reported: no other start is sent until it ends', async () => {
    await cancelBeforeReport();
    expect(isCaptureBusy()).toBe(true);
    await captureOne(demos[0].streaks[0]);
    expect(ipc.calls.filter(([name]) => name === 'start_capture_batch')).toHaveLength(1);
    expect(cancel.disabled).toBe(true);
    await send('capture_status', { running: false, cancelled: true });
    expect(isCaptureBusy()).toBe(false);
  });

  it('comes back, and Start stays off, when the cancel failed on a running batch', async () => {
    await startBatch();
    ipc.answers.cancel_capture_batch = async () => { throw new Error('no answer'); };
    await cancel.click();
    await answered();
    expect([start.disabled, cancel.disabled]).toEqual([true, false]);
    expect(isCaptureRunning()).toBe(true);
  });

  it('comes back when the one sent again failed', async () => {
    await cancelBeforeReport();
    ipc.answers.cancel_capture_batch = async () => { throw new Error('no answer'); };
    await send('capture_status', { running: true, stage: 'preparing', index: 0, total: 0 });
    await answered();
    expect([start.disabled, cancel.disabled]).toEqual([true, false]);
    expect(isCaptureCancelled()).toBe(false);
  });

  it('stays off when the batch ended before the cancel failed', async () => {
    await startBatch();
    let fail;
    ipc.answers.cancel_capture_batch = () => new Promise((_resolve, reject) => { fail = reject; });
    await cancel.click();
    demos[0].streaks[0].selected = true;
    await send('capture_status', { running: false, cancelled: true });
    fail(new Error('no answer'));
    await answered();
    expect([start.disabled, cancel.disabled]).toEqual([false, true]);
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

describe('Watch in Game, Test Capture and the OBS test, which a batch keeps off', () => {
  const NO_HOOK_DLL = 'no hook DLL'; // the next check: seen once a try is let through
  const tryButton = (action) => {
    let onTry;
    vi.stubGlobal('document', { ...document, addEventListener: (type, fn) => { if (type === TRY_EVENT) onTry = fn; } });
    createWatchInGame({ getState: () => ({}) });
    return async () => {
      showToast.mockClear();
      onTry({ detail: { action, demo: {}, streak: highlight({ source_demo: DEMO }) } });
      await vi.waitFor(() => expect(showToast).toHaveBeenCalled());
      return showToast.mock.calls[0][0];
    };
  };
  const obsButton = () => {
    const parts = {};
    vi.stubGlobal('document', { ...document, getElementById: (id) => (parts[id] ??= element()) });
    createObsCaptureTest({ getState: () => ({}) });
    return async () => {
      await parts['obs-capture-test-btn'].click();
      return parts['obs-test-result'].textContent;
    };
  };
  const { WATCH_IN_GAME, OBS_TEST } = STRINGS;

  it.each([
    ['Watch in Game', () => tryButton('watch'), WATCH_IN_GAME.CAPTURE_RUNNING, WATCH_IN_GAME.failed(NO_HOOK_DLL)],
    ['Test Capture', () => tryButton('test'), WATCH_IN_GAME.CAPTURE_RUNNING, WATCH_IN_GAME.testFailed(NO_HOOK_DLL)],
    ['the OBS test', obsButton, OBS_TEST.BATCH_RUNNING, NO_HOOK_DLL],
  ])('%s is refused before the first report, and free once a cancelled batch is silent', async (_name, wire, refused, letThrough) => {
    ipc.answers.watch_hook_dll_missing = () => NO_HOOK_DLL;
    const press = wire();
    try {
      demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
      await start.click();
      ipc.answers.capture_hook_dll_missing = () => NO_HOOK_DLL;
      expect(isCaptureRunning()).toBe(false);
      expect(await press()).toBe(refused);
      await send('capture_status', { running: true, stage: 'capturing', index: 0, total: 1 });
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      await cancel.click();
      await vi.advanceTimersByTimeAsync(SILENT_MS - 1);
      expect(await press()).toBe(refused);
      await vi.advanceTimersByTimeAsync(1);
      expect(await press()).toBe(letThrough);
    } finally {
      vi.useRealTimers();
      vi.unstubAllGlobals();
    }
    expect(ipc.calls.filter(([name]) => name === 'start_capture_batch')).toHaveLength(1);
  });
});

describe('the space a batch needs', () => {
  it('goes by the boxes as they are once the folders have answered', async () => {
    demos = [{ path: DEMO, name: 'two_maps.dem', map_name: 'dod_anzio', streaks: [highlight({ selected: true })] }];
    page['#config-capture-mode'] = element({ value: 'agr' });
    page['#config-agr-fps'] = element({ value: '' });
    page['#config-post-roll'] = element({ value: '1' });
    try {
      const before = await refreshLaunchGuard();
      expect(before.agrFpsMissing).toBe(true);
      ipc.answers.calculate_export_pool_space = async () => {
        page['#config-agr-fps'].value = '60';
        page['#config-post-roll'].value = '9';
        return 500e9;
      };
      const corrected = await refreshLaunchGuard();
      expect(corrected).toMatchObject({ agrFpsMissing: false, blocked: false });
      expect(corrected).toEqual(await refreshLaunchGuard());
      expect(corrected.requiredBytes).not.toBe(before.requiredBytes);
    } finally {
      ['#config-capture-mode', '#config-agr-fps', '#config-post-roll'].forEach((id) => { delete page[id]; });
    }
  });
});
