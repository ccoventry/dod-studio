// A scan's demos go into whichever project is open when they come in, so the
// one they were added to stays open until then (project_session.js asks
// refuseDuringScan before it opens another or starts a New Session).

import { describe, it, expect, vi, beforeEach } from 'vitest';

const h = vi.hoisted(() => ({ scans: [] }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  // Each call stays pending until the test settles it.
  scanDirectory: () => new Promise((resolve, reject) => { h.scans.push({ resolve, reject }); }),
  cancelScan: vi.fn(),
  logFrontendEvent: vi.fn(),
  filesExist: vi.fn(async (paths) => paths.map(() => true)),
  readProjectFile: vi.fn(async () => JSON.stringify({ schema: 2, demos: [{ path: 'C:/demos/theirs.dem', name: 'theirs.dem', streaks: [] }] })),
  writeProjectFile: vi.fn(),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
}));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn(), clearCheckedPaths: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./nav.js', () => ({ switchNavTab: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn(), shownDemos: () => [] }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./project_open_progress.js', () => ({
  createProjectOpenProgress: () => ({ opening() {}, opened() {}, searching: () => () => {}, searched() {} }),
}));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()),
  queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn() }),
}));
vi.stubGlobal('document', { querySelector: () => null });

const { createQueueScan } = await import('./queue_scan.js');
const { createProjectSession } = await import('./project_session.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

const tick = () => new Promise((r) => { setTimeout(r, 0); });
const demo = (name) => ({ path: `C:/demos/${name}`, name, streaks: [] });
const found = (...names) => ({ demos: names.map(demo), unchanged: 0, copies: [], cancelled: false });

/** The queue with its scan and its project, as main.js wires them. */
function makeApp(options = {}) {
  let demos = [demo('mine.dem')];
  const scan = createQueueScan({
    getDemos: () => demos,
    setSelectedDemoIdx: vi.fn(),
    selectDemoAndRenderDetail: vi.fn(),
    updateDemoFooter: vi.fn(),
    markProjectDirty: vi.fn(),
    readScanWorkers: () => 1,
    offerIdenticalCopies: vi.fn(),
    persistAppSettings: vi.fn(),
    ...options,
  });
  const session = createProjectSession({
    getDemos: () => demos,
    replaceDemos: (d) => { demos = d; },
    loadDemos: (d) => { demos = d; },
    getTakeIndex: () => ({}),
    setTakeIndex: () => {},
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
    refuseDuringScan: scan.refuseDuringScan,
  });
  return { scan, session, names: () => demos.map((d) => d.name) };
}

beforeEach(() => {
  vi.clearAllMocks();
  h.scans = [];
});

describe('opening another project while demos are being scanned', () => {
  it.each([
    ['Open', (session) => session.openProject('D:/p/theirs.dodstudio')],
    ['New Session', (session) => session.newSession()],
  ])('%s is refused, so the demos land in the project they were added to', async (_, replace) => {
    const { scan, session, names } = makeApp();
    const run = scan.triggerAutoScan(['C:/demos/added.dem']);
    await tick();
    await replace(session);
    h.scans[0].resolve(found('added.dem'));
    await run;
    expect(names()).toEqual(['mine.dem', 'added.dem']);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.SCAN_HOLDS_PROJECT, 'warning', 8000);
  });

  it('is refused while one scan still waits for its turn behind another', async () => {
    const { scan } = makeApp();
    const runs = [scan.triggerAutoScan(['C:/demos/a.dem']), scan.triggerAutoScan(['C:/demos/b.dem'])];
    await tick();
    h.scans[0].resolve(found('a.dem'));
    await runs[0];
    expect(scan.refuseDuringScan()).toBe(true);
    await tick();
    h.scans[1].resolve(found('b.dem'));
    await runs[1];
    expect(scan.refuseDuringScan()).toBe(false);
  });

  it('goes ahead once the demos are in, while their matches are still looked for', async () => {
    let grouped;
    const { scan, session, names } = makeApp({ regroupMatches: () => new Promise((resolve) => { grouped = resolve; }) });
    const run = scan.triggerAutoScan(['C:/demos/added.dem']);
    await tick();
    h.scans[0].resolve(found('added.dem'));
    await vi.waitFor(() => expect(grouped).toBeTypeOf('function'));
    expect(scan.isScanning()).toBe(true);
    expect(await session.openProject('D:/p/theirs.dodstudio')).toBe(true);
    grouped();
    await run;
    expect(names()).toEqual(['theirs.dem']);
  });

  it('goes ahead after a scan that failed', async () => {
    const { scan, session } = makeApp();
    const run = scan.triggerAutoScan(['C:/demos/gone']);
    await tick();
    h.scans[0].reject(new Error('gone'));
    expect(await run).toBe(false);
    expect(await session.openProject('D:/p/theirs.dodstudio')).toBe(true);
  });
});
