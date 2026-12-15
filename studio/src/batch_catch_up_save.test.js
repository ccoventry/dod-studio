// A batch caught up on in the open project is saved with it when the marks are
// its only change (#1344). The catch-up marked the project twice when
// captured highlights were still ticked (the unticks, then the marks), and the
// real saveIfOnlyChange counts exactly one mark, so the project stayed unsaved
// (#1984). Here the catch-up runs against the real project session.

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map((p) => p === 'D:/p/movie.dodstudio')),
  readProjectFile: vi.fn(),
  writeProjectFile: vi.fn(async () => {}),
  writeTextFile: vi.fn(async () => {}),
  catchUpUnwatchedBatches: vi.fn(),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => [{ exists: true, renders: [] }]),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./dialog_wait.js', () => ({ whileDialogOpens: (open) => open() }));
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
const ipc = await import('./ipc_bridge.js');

const PATH = 'D:/p/movie.dodstudio';
const settle = () => new Promise((resolve) => { setTimeout(resolve, 0); });

function projectText(selected) {
  const streaks = [
    { player_index: 1, start_tick: 10, end_tick: 20, kills: [[10], [20]], status: 'Pending', curation: 'Keep', selected },
    { player_index: 1, start_tick: 30, end_tick: 40, kills: [[30], [40]], status: 'Pending', curation: 'Keep', selected },
  ];
  return { text: JSON.stringify({ version: '0.12.0', demos: [{ path: 'C:/demos/a.dem', name: 'a.dem', streaks }] }), streaks };
}

/** An open, saved project and a catch-up wired to its real session. */
async function openWith(selected) {
  let demos = [];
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
    onStatusChange: () => {},
  });
  ipc.readProjectFile.mockResolvedValue(projectText(selected).text);
  await session.openProject(PATH);
  await settle();
  ipc.writeProjectFile.mockClear();
  const log = vi.fn();
  const toast = vi.fn();
  const onStatusChange = vi.fn();
  const catchUp = createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => takeIndex, getSessionPath: () => session.currentPath(),
    onStatusChange: () => { onStatusChange(); session.markProjectDirty(); }, saveIfOnlyChange: session.saveIfOnlyChange,
    resume: { offer: vi.fn(async () => {}) },
    io: { catchUp: vi.fn(), readProject: vi.fn(), writeProject: vi.fn(), exists: vi.fn(), listen: vi.fn(), toast, log },
  });
  const batch = {
    session_id: 's', project_path: PATH,
    streak_uids: demos[0].streaks.map((s) => streakUid(demos[0].path, { ...s })),
    blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0, 1] }],
  };
  return { session, catchUp, batch, demos: () => demos, log, toast, onStatusChange };
}

beforeEach(() => { ipc.writeProjectFile.mockClear(); });

describe('a batch caught up on in the open project (#1984)', () => {
  it('saves the project when the captured highlights were still ticked', async () => {
    const t = await openWith(true);
    expect(t.demos()[0].streaks.every((s) => s.selected)).toBe(true);
    await t.catchUp.applyBatches([t.batch]);
    expect(t.demos()[0].streaks.map((s) => [s.status, s.selected])).toEqual([['Captured', false], ['Captured', false]]);
    expect(ipc.writeProjectFile.mock.calls.at(-1)[0]).toBe(PATH);
    expect(t.session.needsSavePrompt()).toBe(false);
    expect(t.log).toHaveBeenCalledWith(expect.stringContaining('saved the open project movie.dodstudio'));
  });

  it('saves the project when nothing was ticked', async () => {
    const t = await openWith(false);
    await t.catchUp.applyBatches([t.batch]);
    expect(ipc.writeProjectFile.mock.calls.at(-1)[0]).toBe(PATH);
    expect(t.session.needsSavePrompt()).toBe(false);
  });

  it('leaves it unsaved, and logs why, when the user had other edits', async () => {
    const t = await openWith(true);
    t.session.markProjectDirty();
    await t.catchUp.applyBatches([t.batch]);
    expect(ipc.writeProjectFile).not.toHaveBeenCalled();
    expect(t.session.needsSavePrompt()).toBe(true);
    expect(t.log).toHaveBeenCalledWith(expect.stringContaining('did not save it'));
  });

  it('names the failed save, not other edits, and stays unsaved, when the write fails', async () => {
    const t = await openWith(true);
    ipc.writeProjectFile.mockRejectedValueOnce(new Error('disk full'));
    await t.catchUp.applyBatches([t.batch]);
    expect(t.session.needsSavePrompt()).toBe(true);
    expect(t.log).toHaveBeenCalledWith(expect.stringContaining('the save failed'));
  });

  it('logs that no clip was captured, and saves nothing, for a batch that captured nothing', async () => {
    const t = await openWith(true);
    const quiet = { ...t.batch, streak_uids: [], blocks: [{ take_key: 's/b0', captured: false, source_streak_indices: [] }] };
    await t.catchUp.applyBatches([quiet]);
    expect(t.log).toHaveBeenCalledWith(expect.stringContaining('no clip of the batch was captured'));
    expect(ipc.writeProjectFile).not.toHaveBeenCalled();
    expect(t.session.needsSavePrompt()).toBe(false);
  });

  it('leaves the project and its unsaved state alone for a batch of other demos (#2041)', async () => {
    const t = await openWith(true);
    const other = { ...t.batch, streak_uids: ['x:1', 'x:2'], blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0, 1] }] };
    await t.catchUp.applyBatches([other]);
    expect(ipc.writeProjectFile).not.toHaveBeenCalled();
    expect(t.session.needsSavePrompt()).toBe(false);
    expect(t.demos()[0].streaks.map((s) => [s.status, s.selected])).toEqual([['Pending', true], ['Pending', true]]);
    expect(t.log).not.toHaveBeenCalledWith(expect.stringContaining('saved the open project'));
    expect(t.toast).toHaveBeenCalledWith(expect.stringContaining('Nothing was marked'), expect.anything());
    expect(t.toast).not.toHaveBeenCalledWith(expect.stringContaining('Saved them'), expect.anything());
  });

  it('keeps unsaved edits unsaved, and marks nothing more, for a batch of other demos (#2041)', async () => {
    const t = await openWith(true);
    t.session.markProjectDirty();
    const other = { ...t.batch, streak_uids: ['x:1'], blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0] }] };
    await t.catchUp.applyBatches([other]);
    expect(ipc.writeProjectFile).not.toHaveBeenCalled();
    expect(t.session.needsSavePrompt()).toBe(true);
    // Nothing more marks the project, and the toast does not claim a save.
    expect(t.onStatusChange).not.toHaveBeenCalled();
    expect(t.toast).toHaveBeenCalledWith(expect.stringContaining('Nothing was marked'), expect.anything());
  });

  it('says nothing was captured, not that nothing needed marking, for a batch that captured no clip', async () => {
    const t = await openWith(true);
    const none = { ...t.batch, blocks: [{ take_key: 's/b0', captured: false, source_streak_indices: [0, 1] }] };
    await t.catchUp.applyBatches([none]);
    expect(t.toast).not.toHaveBeenCalledWith(expect.stringContaining('Nothing was marked'), expect.anything());
    expect(t.log).toHaveBeenCalledWith(expect.stringContaining('no clip of the batch was captured'));
    expect(t.log).not.toHaveBeenCalledWith(expect.stringContaining('needed marking'));
  });

  it('marks only the highlights it matches when part of a batch is in the queue (#2041)', async () => {
    const t = await openWith(false);
    const uids = t.demos()[0].streaks.map((s) => streakUid(t.demos()[0].path, { ...s }));
    const part = { ...t.batch, streak_uids: [uids[0], 'x:9'], blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0, 1] }] };
    await t.catchUp.applyBatches([part]);
    expect(t.demos()[0].streaks.map((s) => s.status)).toEqual(['Captured', 'Pending']);
    expect(ipc.writeProjectFile.mock.calls.at(-1)[0]).toBe(PATH);
  });

  it('saves once when the same batch is applied twice (#2041)', async () => {
    const t = await openWith(false);
    await t.catchUp.applyBatches([t.batch]);
    const writes = ipc.writeProjectFile.mock.calls.length;
    expect(writes).toBeGreaterThan(0);
    await t.catchUp.applyBatches([t.batch]);
    expect(ipc.writeProjectFile).toHaveBeenCalledTimes(writes);
    expect(t.session.needsSavePrompt()).toBe(false);
  });

  it('saves each of several batches in turn and ends saved', async () => {
    const t = await openWith(true);
    await t.catchUp.applyBatches([t.batch, { ...t.batch, session_id: 's2', blocks: [{ ...t.batch.blocks[0], take_key: 's2/b0' }] }]);
    expect(t.log.mock.calls.filter(([line]) => line.includes('saved the open project movie.dodstudio'))).toHaveLength(2);
    expect(t.session.needsSavePrompt()).toBe(false);
  });

  it('ends saved when the open\'s render pick-up lands after the catch-up', async () => {
    const mk = (a, status, selected) => ({ player_index: 1, start_tick: a, end_tick: a + 10, kills: [[a], [a + 10]], status, curation: 'Keep', selected });
    const streaks = [mk(10, 'Captured', false), mk(30, 'Captured', false), mk(50, 'Pending', true)];
    const demo = { path: 'C:/demos/a.dem', name: 'a.dem', streaks };
    const uid = (s) => streakUid(demo.path, { ...s });
    ipc.readProjectFile.mockResolvedValue(JSON.stringify({
      version: '0.12.0', demos: [demo],
      takeIndex: { 'old/b0': [uid(streaks[0]), uid(streaks[1])] },
      takeCaptures: { 'old/b0': { session_id: 'old', take_folder: 'D:/caps/old/b0' } },
    }));
    let release;
    ipc.takeCaptureStates.mockImplementationOnce(() => new Promise((resolve) => {
      release = () => resolve([{ exists: true, renders: [{ started_unix_ms: 5, stream: 'all', outcome: 'finished', output_path: 'C:/clips/a.mov' }] }]);
    }));
    let demos = [];
    let takeIndex = {};
    const session = createProjectSession({
      getDemos: () => demos, replaceDemos: (d) => { demos = d; }, loadDemos: (d) => { demos = d; },
      getTakeIndex: () => takeIndex, setTakeIndex: (i) => { takeIndex = i; },
      getProjectTeams: () => null, setProjectTeams: () => {}, checkMissingDemos: async () => {}, onStatusChange: () => {},
    });
    await session.openProject(PATH);
    const catchUp = createBatchCatchUp({
      getDemos: () => demos, getTakeIndex: () => takeIndex, getSessionPath: () => session.currentPath(),
      onStatusChange: () => session.markProjectDirty(), saveIfOnlyChange: session.saveIfOnlyChange,
      resume: { offer: vi.fn(async () => {}) },
      io: { catchUp: vi.fn(), readProject: vi.fn(), writeProject: vi.fn(), exists: vi.fn(), listen: vi.fn(), toast: vi.fn(), log: vi.fn() },
    });
    const batch = {
      session_id: 'new', project_path: PATH, streak_uids: demos[0].streaks.map(uid),
      blocks: [{ take_key: 'new/b0', captured: true, source_streak_indices: [2] }],
    };
    // The catch-up waits for the pick-up, then saves as the only change.
    const applied = catchUp.applyBatches([batch]);
    release();
    await applied;
    await settle();
    expect(demos[0].streaks.map((s) => s.status)).toEqual(['Rendered', 'Rendered', 'Captured']);
    expect(session.needsSavePrompt()).toBe(false);
  });

  it('says no project file is open when there is none', async () => {
    const log = vi.fn();
    const demos = [{ path: 'C:/demos/a.dem', streaks: [{ player_index: 1, start_tick: 10, end_tick: 20, kills: [[10], [20]], status: 'Pending', selected: true }] }];
    const catchUp = createBatchCatchUp({
      getDemos: () => demos, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: () => {},
      resume: { offer: vi.fn(async () => {}) },
      io: { catchUp: vi.fn(), readProject: vi.fn(), writeProject: vi.fn(), exists: vi.fn(), listen: vi.fn(), toast: vi.fn(), log },
    });
    const batch = {
      session_id: 's', project_path: null, streak_uids: [streakUid('C:/demos/a.dem', { ...demos[0].streaks[0] })],
      blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0] }],
    };
    await catchUp.applyBatches([batch]);
    expect(log).toHaveBeenCalledWith(expect.stringContaining('no project file is open'));
    expect(ipc.writeProjectFile).not.toHaveBeenCalled();
  });
});
