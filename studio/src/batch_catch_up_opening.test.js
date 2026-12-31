// A batch caught up on while its own project is being opened: Studio started by
// double-clicking the project runs both side by side. The marks written to the
// file meanwhile were not in the copy being opened, and its next save wiped
// them. Also a project first saved while its batch ran, which the batch's
// manifest has to name. Here the catch-up runs against the real project session
// and both use one pretend disk.

import { describe, it, expect, vi, beforeEach } from 'vitest';

const disk = vi.hoisted(() => ({ files: {}, readForOpen: null }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map((p) => p in disk.files)),
  readProjectFile: vi.fn((path) => (disk.readForOpen ?? (async (p) => disk.files[p]))(path)),
  writeProjectFile: vi.fn(async (path, text) => { disk.files[path] = text; }),
  writeTextFile: vi.fn(),
  catchUpUnwatchedBatches: vi.fn(),
  checkWaitingClips: vi.fn(),
  defaultProjectsDir: vi.fn(async () => 'D:/p'),
  takeCaptureStates: vi.fn(async () => [{ exists: true, renders: [] }]),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: () => {} }));
vi.mock('./master_pane.js', () => ({ clearCheckedPaths: () => {} }));
vi.mock('./nav.js', () => ({ switchNavTab: () => {} }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: () => {} }));
vi.mock('./queue_filters.js', () => ({ dropOtherPlayersSavedStreaks: () => false }));
vi.mock('./project_open_progress.js', () => ({
  createProjectOpenProgress: () => ({ opening() {}, opened() {}, searching() {}, searched() {} }),
}));

globalThis.document = { querySelector: () => null };

const { createProjectSession } = await import('./project_session.js');
const { createBatchCatchUp } = await import('./batch_catch_up.js');
const { streakUid } = await import('./take_index.js');
const { pickSaveFile } = await import('./pick_path.js');

const PATH = 'D:/p/movie.dodstudio';
const settle = () => new Promise((resolve) => { setTimeout(resolve, 0); });
const highlight = () => ({ player_index: 1, start_tick: 10, end_tick: 20, kills: [[10], [20]], status: 'Pending', curation: 'Keep', selected: true });
const queue = () => [{ path: 'C:/demos/a.dem', name: 'a.dem', streaks: [highlight()] }];
const statusIn = (demos) => demos[0].streaks[0].status;
const batch = {
  session_id: 's', project_path: PATH, streak_uids: [streakUid('C:/demos/a.dem', highlight())],
  blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0] }],
};

function studio({ demos = [], io = {}, ...app } = {}) {
  let takeIndex = {};
  const session = createProjectSession({
    getDemos: () => demos,
    replaceDemos: (d) => { demos = d; },
    loadDemos: (d) => { demos = d; },
    getTakeIndex: () => takeIndex,
    setTakeIndex: (i) => { takeIndex = i; },
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
    ...app,
  });
  const toast = vi.fn();
  const catchUp = createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => takeIndex, getSessionPath: session.currentPath, isLoading: session.isLoading,
    onStatusChange: session.markProjectDirty, saveIfOnlyChange: session.saveIfOnlyChange,
    resume: { offer: vi.fn(async () => {}) },
    io: {
      catchUp: vi.fn(), listen: vi.fn(), toast, log: vi.fn(), wait: settle,
      readProject: async (p) => disk.files[p], writeProject: async (p, text) => { disk.files[p] = text; },
      exists: async (paths) => paths.map((p) => p in disk.files), ...io,
    },
  });
  return { session, catchUp, toast, demos: () => demos };
}

beforeEach(() => {
  disk.files = { [PATH]: JSON.stringify({ version: '0.12.0', demos: queue() }) };
  disk.readForOpen = null;
});

describe("a batch caught up on while its project is being opened", () => {
  it('waits for the file being read, and marks the open project', async () => {
    let read;
    disk.readForOpen = () => {
      disk.readForOpen = null; // the open's own read; a save's look at the file answers at once
      const text = disk.files[PATH];
      return new Promise((resolve) => { read = () => resolve(text); });
    };
    const t = studio();
    const opening = t.session.openProject(PATH);
    await settle();
    const marking = t.catchUp.applyBatches([batch]);
    await settle();
    read();
    await Promise.all([opening, marking]);
    expect(statusIn(t.demos())).toBe('Captured');
    expect(statusIn(JSON.parse(disk.files[PATH]).demos)).toBe('Captured');
  });

  it('marks the open project too when it was opened while the file was being marked', async () => {
    let t;
    // The open reads the file as it was, just before the marks are written.
    const writeProject = async (path, text) => {
      await t.session.openProject(PATH);
      disk.files[path] = text;
    };
    t = studio({ io: { writeProject } });
    await t.catchUp.applyBatches([batch]);
    await settle();
    expect(statusIn(t.demos())).toBe('Captured');
    expect(statusIn(JSON.parse(disk.files[PATH]).demos)).toBe('Captured');
    expect(t.toast).toHaveBeenCalledTimes(1);
  });

  it('waits for every file being read when a second project is opened meanwhile', async () => {
    const other = 'D:/p/other.dodstudio';
    disk.files[other] = JSON.stringify({ version: '0.12.0', demos: [] });
    let read;
    const asItWas = disk.files[PATH];
    const slowly = new Promise((resolve) => { read = () => resolve(asItWas); });
    disk.readForOpen = async (path) => (path === PATH && read ? slowly : disk.files[path]);
    const t = studio();
    const opening = t.session.openProject(PATH);
    await settle();
    await t.session.openProject(other);
    const marking = t.catchUp.applyBatches([batch]);
    for (let i = 0; i < 4; i += 1) await settle();
    expect(statusIn(JSON.parse(disk.files[PATH]).demos)).toBe('Pending');
    disk.readForOpen = null; // a save's look at the file answers at once
    read();
    await Promise.all([opening, marking]);
    expect(statusIn(t.demos())).toBe('Captured');
    expect(statusIn(JSON.parse(disk.files[PATH]).demos)).toBe('Captured');
  });

  it('marks only the file when another project is open', async () => {
    disk.files['D:/p/other.dodstudio'] = JSON.stringify({ version: '0.12.0', demos: queue() });
    const t = studio();
    await t.session.openProject('D:/p/other.dodstudio');
    await t.catchUp.applyBatches([batch]);
    expect(statusIn(t.demos())).toBe('Pending');
    expect(statusIn(JSON.parse(disk.files[PATH]).demos)).toBe('Captured');
  });
});

describe('a project saved to another file', () => {
  it('names a .json project\'s new file to the batch once it is switched to .dodstudio', async () => {
    const [json, renamed] = ['D:/p/m.json', 'D:/p/m.dodstudio'];
    disk.files[json] = disk.files[PATH];
    const onSavedAs = vi.fn(async () => {});
    const t = studio({ onSavedAs, offerConvert: async () => renamed });
    await t.session.openProject(json);
    expect(t.session.currentPath()).toBe(renamed);
    expect(onSavedAs.mock.calls).toEqual([[renamed]]);
  });

  it('names the file to the batch running from it, before the save is done', async () => {
    const told = [];
    const onSavedAs = vi.fn(async (path) => { await settle(); told.push(path); });
    const t = studio({ demos: queue(), onSavedAs });
    t.session.markProjectDirty();
    pickSaveFile.mockResolvedValueOnce('D:/p/new.dodstudio');
    expect(await t.session.saveProjectSession()).toBe(true);
    expect(told).toEqual(['D:/p/new.dodstudio']);
    // Saved again to the same file: the batch has it already.
    t.session.markProjectDirty();
    await t.session.saveProjectSession();
    expect(onSavedAs).toHaveBeenCalledTimes(1);
  });
});
