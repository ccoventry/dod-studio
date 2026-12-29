import { describe, it, expect, vi, beforeEach } from 'vitest';

// A demo is out of the queue between its split or repair and the scan of what
// it wrote: its marks are in no row then, and must be neither left out of a
// project saved meanwhile nor lost when the scan brings nothing in.
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), repairDemo: vi.fn(), demoSplitStatus: vi.fn(), demoRepairable: vi.fn(),
  writeProjectFile: vi.fn(), readProjectFile: vi.fn(), filesExist: vi.fn(async (paths) => paths.map(() => false)), defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
}));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn(() => 'Repaired and split') }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: () => {} }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: () => {} }));
vi.mock('./master_pane.js', () => ({ clearCheckedPaths: () => {} }));
vi.mock('./nav.js', () => ({ switchNavTab: () => {} }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: () => {} }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn(async () => 'D:/p/mine.dodstudio') }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(),
  queueProgress: vi.fn(() => ({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 })),
}));
globalThis.document = { querySelector: () => null };

const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { createProjectSession } = await import('./project_session.js');
const { repairDemo, splitDemoAuto, writeProjectFile } = await import('./ipc_bridge.js');
const { repairThenSplit } = await import('./repair_split.js');
const { showToast } = await import('./toast.js');
const { swapCameIn, withSwappedDemos } = await import('./demo_swap.js');

const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
const FIRST = { index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 };
const SECOND = { index: 1, path: 'C:/demos/two_split2_anzio.dem', map: 'dod_anzio', seconds: 600, size_bytes: 1 };

/** A queue of one marked demo, and the app around it: `scan` runs with the
 *  queue, for a test to save during it and add what it brings in. */
function app(scan) {
  const demo = {
    path: 'C:/demos/two.dem', name: 'two.dem', signon_maps: ['dod_armory', 'dod_anzio'],
    streaks: [{ ...player, kills, curation: 'Keep', notes: 'mine' }],
  };
  const queue = { demos: [demo] };
  const wiring = {
    getDemos: () => queue.demos,
    removeDemo: (d) => { queue.demos = queue.demos.filter((x) => x !== d); },
    replaceDemos: (demos) => { queue.demos = demos; },
    scan: vi.fn(() => scan(queue)),
    getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(), pickedDemosPresent: vi.fn(), replaceInGroup: vi.fn(),
  };
  return { demo, queue, wiring };
}

/** The three jobs that swap a demo, each started on `demo`. */
const JOBS = {
  Split: (wiring, demo) => createQueueSplit(wiring).splitQueuedDemo(demo),
  Repair: (wiring, demo) => createQueueRepair(wiring).repairQueuedDemo(demo),
  'Repair & Split': (wiring, demo) => createQueueRepair(wiring).repairAndSplitQueuedDemo(demo),
};

beforeEach(() => {
  vi.clearAllMocks();
  splitDemoAuto.mockResolvedValue({ written: [FIRST, SECOND], left_out: [], cancelled: false });
  const repaired = { verdict: 'repaired', written: FIRST.path, holes: [], percent_kept: 98, seconds_lost: 1 };
  repairDemo.mockResolvedValue(repaired);
  repairThenSplit.mockResolvedValue({ result: repaired, written: [FIRST, SECOND] });
});

describe.each(Object.keys(JOBS))('%s of a queued demo', (kind) => {
  it('keeps the demo and its marks in a project saved while its new files are scanned in', async () => {
    let session;
    const { demo, queue, wiring } = app(async (q) => {
      session.markProjectDirty();
      expect(await session.saveProjectSession()).toBe(true);
      q.demos.push({ path: FIRST.path, map_name: 'dod_armory', streaks: [{ ...player, kills }] });
    });
    session = createProjectSession({
      getDemos: wiring.getDemos, replaceDemos() {}, loadDemos() {}, getTakeIndex: () => ({}), setTakeIndex() {},
      getProjectTeams: () => null, setProjectTeams() {}, checkMissingDemos: async () => {},
    });
    await JOBS[kind](wiring, demo);
    const saved = JSON.stringify(writeProjectFile.mock.calls[0]);
    expect(saved).toContain('two.dem');
    expect(saved).toContain('mine');
    // Once it's over the marks are the new file's, and only that is saved.
    expect(queue.demos.map((d) => d.path)).toEqual([FIRST.path]);
    expect(queue.demos[0].streaks[0]).toMatchObject({ curation: 'Keep', notes: 'mine' });
    expect(withSwappedDemos(queue.demos)).toBe(queue.demos);
  });

  it('puts the demo back with its marks when the scan brings nothing in', async () => {
    const { demo, queue, wiring } = app(async () => false);
    await JOBS[kind](wiring, demo);
    expect(queue.demos).toEqual([demo]);
    expect(demo.streaks[0]).toMatchObject({ curation: 'Keep', notes: 'mine' });
    expect(showToast).toHaveBeenLastCalledWith(expect.stringContaining('two.dem is back in the queue with its marks'), 'warning', 10000);
  });

  it('puts it back when the scan throws, too', async () => {
    const { demo, queue, wiring } = app(async () => { throw new Error('test'); });
    await expect(JOBS[kind](wiring, demo)).rejects.toThrow('test');
    expect(queue.demos).toEqual([demo]);
    expect(withSwappedDemos(queue.demos)).toBe(queue.demos);
  });

  it('carries the marks and the place in a group when the scan throws after the new file came in', async () => {
    const { demo, queue, wiring } = app(async (q) => {
      q.demos.push({ path: FIRST.path, map_name: 'dod_armory', streaks: [{ ...player, kills }] });
      throw new Error('test');
    });
    await expect(JOBS[kind](wiring, demo)).rejects.toThrow('test');
    expect(queue.demos.map((d) => d.path)).toEqual([FIRST.path]);
    expect(wiring.replaceInGroup).toHaveBeenCalledWith(demo, queue.demos[0]);
    expect(queue.demos[0].streaks[0]).toMatchObject({ curation: 'Keep', notes: 'mine' });
  });
});

describe('a demo scanned in again during its swap', () => {
  it('is one row, the one with the marks, saved and put back', async () => {
    let saved;
    const { demo, queue, wiring } = app(async (q) => {
      q.demos.push({ path: 'c:/demos/TWO.dem', streaks: [] });
      saved = withSwappedDemos(q.demos);
    });
    await JOBS.Split(wiring, demo);
    expect(saved).toEqual([demo]);
    expect(queue.demos).toEqual([demo]);
  });
});

describe('swapCameIn', () => {
  it("asks for the first map's piece, or any when that map was too short to write", () => {
    const only = (w) => [{ path: w.path }];
    expect(swapCameIn([FIRST, SECOND], only(FIRST))).toBe(true);
    expect(swapCameIn([FIRST, SECOND], only(SECOND))).toBe(false);
    expect(swapCameIn([SECOND], only(SECOND))).toBe(true);
    expect(swapCameIn([SECOND], [])).toBe(false);
  });
});
