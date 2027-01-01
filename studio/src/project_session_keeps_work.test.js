// A save and an open never cost the user the work of another project: a file
// that isn't a project isn't opened, a save under way stays with its own
// project, and what another window saved into the file is kept.

import { describe, it, expect, vi, beforeEach } from 'vitest';

const disk = vi.hoisted(() => ({ files: new Map(), holdWrite: null, holdExists: null }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map((p) => disk.files.has(p))),
  readProjectFile: vi.fn(async (path) => {
    if (!disk.files.has(path)) throw new Error(`no file ${path}`);
    return disk.files.get(path);
  }),
  writeProjectFile: vi.fn(async (path, text) => {
    if (disk.holdWrite) await disk.holdWrite;
    disk.files.set(path, text);
  }),
  defaultProjectsDir: vi.fn(async () => 'D:/p'),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./moved_demos_dialog.js', () => ({ closeMovedDemosDialog: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: () => {} }));
vi.mock('./master_pane.js', () => ({ clearCheckedPaths: () => {} }));
vi.mock('./nav.js', () => ({ switchNavTab: () => {} }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: () => {} }));
vi.mock('./project_open_progress.js', () => ({
  createProjectOpenProgress: () => ({ opening() {}, opened() {}, searching: () => () => {}, searched() {} }),
}));

globalThis.document = { querySelector: () => null };

const { createProjectSession } = await import('./project_session.js');
const { showToast } = await import('./toast.js');
const { pickSaveFile } = await import('./pick_path.js');

const demo = (name) => ({ path: `D:/demos/${name}.dem`, name: `${name}.dem`, streaks: [] });
const project = (...names) => JSON.stringify({
  version: '0.12.0', schema: 2, saveNeeds: 1, demos: names.map(demo), takeIndex: { [`take_${names[0]}`]: [] },
});
const demosIn = (path) => JSON.parse(disk.files.get(path)).demos.map((d) => d.name);

/** A Studio window: its queue and take index, and the session over them. */
function openWindow() {
  const state = { demos: [], takeIndex: {} };
  const session = createProjectSession({
    getDemos: () => state.demos,
    replaceDemos: (d) => { state.demos = d; },
    loadDemos: (d) => { state.demos = d; },
    getTakeIndex: () => state.takeIndex,
    setTakeIndex: (index) => { state.takeIndex = index; },
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
  });
  return { state, session, names: () => state.demos.map((d) => d.name) };
}

beforeEach(() => {
  vi.clearAllMocks();
  disk.files.clear();
  disk.holdWrite = null;
});

describe('a file that is not a project', () => {
  it.each([
    ['another JSON file', '{"hlae_path":"C:/HLAE/HLAE.exe"}'],
    ['a list', '[]'],
    ['demos that are no list', '{"schema":2,"demos":{}}'],
    ['a demo that is no demo', '{"schema":2,"demos":[null]}'],
    ['null', 'null'],
  ])('%s leaves the open project as it is', async (_, text) => {
    const { session, names, state } = openWindow();
    disk.files.set('D:/p/mine.dodstudio', project('mine'));
    disk.files.set('D:/p/other.json', text);
    await session.loadProjectFile('D:/p/mine.dodstudio');
    vi.clearAllMocks();

    expect(await session.loadProjectFile('D:/p/other.json')).toBe(false);
    expect(showToast).toHaveBeenCalledWith(expect.any(String), 'error');
    expect(session.currentPath()).toBe('D:/p/mine.dodstudio');
    expect(Object.keys(state.takeIndex)).toEqual(['take_mine']);
    session.markProjectDirty();
    await session.saveProjectSession();
    expect(names()).toEqual(['mine.dem']);
    expect(disk.files.get('D:/p/other.json')).toBe(text);
  });
});

describe('a save still being written', () => {
  const held = () => {
    let release;
    disk.holdWrite = new Promise((resolve) => { release = resolve; });
    return () => { disk.holdWrite = null; release(); };
  };

  it('stays with its own project when another one opens meanwhile', async () => {
    const { session, names, state } = openWindow();
    disk.files.set('D:/p/a.dodstudio', project('a'));
    disk.files.set('D:/p/b.dodstudio', project('b'));
    await session.loadProjectFile('D:/p/a.dodstudio');
    session.markProjectDirty();
    const release = held();
    const saving = session.saveProjectSession();
    await vi.waitFor(async () => {
      const { writeProjectFile } = await import('./ipc_bridge.js');
      expect(writeProjectFile).toHaveBeenCalled();
    });
    await session.loadProjectFile('D:/p/b.dodstudio');
    release();
    await saving;
    expect(names()).toEqual(['b.dem']);
    expect(session.currentPath()).toBe('D:/p/b.dodstudio');
    state.demos.push(demo('b2'));
    session.markProjectDirty();
    await session.saveProjectSession();
    expect(demosIn('D:/p/a.dodstudio')).toEqual(['a.dem']);
    expect(demosIn('D:/p/b.dodstudio')).toEqual(['b.dem', 'b2.dem']);
  });

  it('does not become the file of a new session', async () => {
    const { session, state } = openWindow();
    disk.files.set('D:/p/a.dodstudio', project('a'));
    await session.loadProjectFile('D:/p/a.dodstudio');
    session.markProjectDirty();
    const release = held();
    const saving = session.saveProjectSession();
    await new Promise((resolve) => { setTimeout(resolve, 5); });
    await session.newSession({ quiet: true });
    release();
    await saving;
    expect(session.currentPath()).toBe(null);
    state.demos.push(demo('new'));
    session.markProjectDirty();
    pickSaveFile.mockResolvedValueOnce(null);
    await session.saveProjectSession();
    expect(demosIn('D:/p/a.dodstudio')).toEqual(['a.dem']);
  });
});

describe('a project another window saved since', () => {
  it("is kept beside the file before this window's save replaces it", async () => {
    const [one, two] = [openWindow(), openWindow()];
    const path = 'D:/p/a.dodstudio';
    disk.files.set(path, project('a'));
    await one.session.loadProjectFile(path);
    await two.session.loadProjectFile(path);
    two.state.demos.push(demo('from_two'));
    two.session.markProjectDirty();
    await two.session.saveProjectSession();
    const savedByTwo = disk.files.get(path);

    one.state.demos.push(demo('from_one'));
    one.session.markProjectDirty();
    await one.session.saveProjectSession();
    expect(demosIn(path)).toEqual(['a.dem', 'from_one.dem']);
    expect([...disk.files.values()]).toContain(savedByTwo);
  });
});
