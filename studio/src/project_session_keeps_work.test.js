// A save and an open never cost the user the work of another project: a file
// that isn't a project isn't opened, a save under way stays with its own
// project, an open asks again once a slow drive has read its file, and what
// another window saved into the file is kept.

import { describe, it, expect, vi, beforeEach } from 'vitest';

const disk = vi.hoisted(() => ({ files: new Map(), holdWrite: null, failHeld: null }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map((p) => disk.files.has(p))),
  readProjectFile: vi.fn(async (path) => {
    if (!disk.files.has(path)) throw new Error(`no file ${path}`);
    return disk.files.get(path);
  }),
  writeProjectFile: vi.fn(async (path, text) => {
    if (disk.holdWrite) await Promise.race([disk.holdWrite, new Promise((_, reject) => { disk.failHeld = reject; })]);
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

// The controls a test clicks: their listeners, by selector.
const clicks = new Map();
const control = (selector) => ({
  disabled: false,
  addEventListener: (type, fn) => { if (type === 'click') clicks.set(selector, fn); },
});
const modal = { style: { display: 'none' } };
const controls = Object.fromEntries(['#unsaved-changes-discard-btn', '#unsaved-changes-cancel-btn', '#unsaved-changes-save-btn', '#load-project-btn']
  .map((selector) => [selector, control(selector)]));
globalThis.document = { querySelector: (selector) => (selector === '#unsaved-changes-modal' ? modal : controls[selector] ?? null) };

const { createProjectSession } = await import('./project_session.js');
const { showToast } = await import('./toast.js');
const { pickPath, pickSaveFile } = await import('./pick_path.js');
const { logFrontendEvent, readProjectFile, writeProjectFile } = await import('./ipc_bridge.js');
const { STRINGS } = await import('./strings.js');

const demo = (name) => ({ path: `D:/demos/${name}.dem`, name: `${name}.dem`, streaks: [] });
const project = (...names) => JSON.stringify({
  version: '0.12.0', schema: 2, saveNeeds: 1, demos: names.map(demo), takeIndex: { [`take_${names[0]}`]: [] },
});
const demosIn = (path) => JSON.parse(disk.files.get(path)).demos.map((d) => d.name);

/** A Studio window: its queue and take index, and the session over them. */
function openWindow() {
  const state = { demos: [], takeIndex: {} };
  const scanning = { now: false };
  const onProjectFile = vi.fn();
  const session = createProjectSession({
    getDemos: () => state.demos,
    replaceDemos: (d) => { state.demos = d; },
    loadDemos: (d) => { state.demos = d; },
    getTakeIndex: () => state.takeIndex,
    setTakeIndex: (index) => { state.takeIndex = index; },
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
    refuseDuringScan: () => scanning.now,
    onProjectFile,
  });
  return { state, session, scanning, onProjectFile, names: () => state.demos.map((d) => d.name) };
}

beforeEach(() => {
  vi.clearAllMocks();
  disk.files.clear();
  disk.holdWrite = null;
  modal.style.display = 'none';
});

describe('a file that is not a project', () => {
  it.each([
    ['another JSON file', '{"hlae_path":"C:/HLAE/HLAE.exe"}'],
    ['a list', '[]'],
    ['demos that are no list', '{"schema":2,"demos":{}}'],
    ['a demo that is no demo', '{"schema":2,"demos":[null]}'],
    ['null', 'null'],
    ['a take index that is a list', '{"schema":2,"demos":[],"takeIndex":[]}'],
    ['a take index that is none', '{"schema":2,"demos":[],"takeIndex":5,"takeCaptures":{"a":{}}}'],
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

/** Holds every write to the disk until the returned call lets them go. */
function holdWrites() {
  let release;
  disk.holdWrite = new Promise((resolve) => { release = resolve; });
  return () => { disk.holdWrite = null; release(); };
}
const writes = (n) => vi.waitFor(() => expect(writeProjectFile).toHaveBeenCalledTimes(n));
const copiesOf = (stem) => [...disk.files.keys()].filter((path) => path.includes(`${stem}.before-save-`));
const A = 'D:/p/a.dodstudio';
const B = 'D:/p/b.dodstudio';

describe('a save still being written', () => {
  /** A window with `a` open and its save held up. */
  async function savingA() {
    const window = openWindow();
    disk.files.set(A, project('a'));
    disk.files.set(B, project('b'));
    await window.session.loadProjectFile(A);
    window.session.markProjectDirty();
    const release = holdWrites();
    const saving = window.session.saveProjectSession();
    await writes(1);
    return { ...window, release, saving };
  }

  it('stays with its own project when another one opens meanwhile', async () => {
    const { session, names, state, release, saving } = await savingA();
    await session.loadProjectFile(B);
    release();
    expect(await saving).toBe(true);
    expect(names()).toEqual(['b.dem']);
    expect(session.currentPath()).toBe(B);
    state.demos.push(demo('b2'));
    session.markProjectDirty();
    await session.saveProjectSession();
    expect(demosIn(A)).toEqual(['a.dem']);
    expect(demosIn(B)).toEqual(['b.dem', 'b2.dem']);
    expect(copiesOf('b')).toEqual([]);
  });

  it('does not become the file of a new session', async () => {
    const { session, state, release, saving } = await savingA();
    await session.newSession({ quiet: true });
    release();
    await saving;
    expect(session.currentPath()).toBe(null);
    state.demos.push(demo('new'));
    session.markProjectDirty();
    pickSaveFile.mockResolvedValueOnce(null);
    await session.saveProjectSession();
    expect(demosIn(A)).toEqual(['a.dem']);
  });

  it('a second save writes the project as it was when it was asked for', async () => {
    const { session, state, release, saving } = await savingA();
    state.demos.push(demo('edit'));
    session.markProjectDirty();
    const second = session.saveProjectSession();
    await new Promise((resolve) => { setTimeout(resolve, 0); });
    state.demos = [];
    session.markProjectDirty();
    release();
    expect(await saving).toBe(true);
    expect(await second).toBe(true);
    expect(demosIn(A)).toEqual(['a.dem', 'edit.dem']);
    expect(session.needsSavePrompt()).toBe(true);
    expect(copiesOf('a')).toEqual([]);
  });

  it('a save waiting its turn is still written when another project opens', async () => {
    const { session, state, release, saving } = await savingA();
    state.demos.push(demo('edit'));
    session.markProjectDirty();
    const second = session.saveProjectSession();
    await session.loadProjectFile(B);
    release();
    await saving;
    expect(await second).toBe(true);
    expect(demosIn(A)).toEqual(['a.dem', 'edit.dem']);
    expect(demosIn(B)).toEqual(['b.dem']);
    expect(copiesOf('a')).toEqual([]);
  });

  it('three saves in line, and a file that is listed already, leave no copy and Open Recent as it is', async () => {
    const { session, state, onProjectFile, release, saving } = await savingA();
    const inLine = ['two', 'three'].map((name) => {
      state.demos.push(demo(name));
      session.markProjectDirty();
      return session.saveProjectSession();
    });
    await session.loadProjectFile(B);
    onProjectFile.mockClear();
    release();
    await Promise.all([saving, ...inLine]);
    expect(demosIn(A)).toEqual(['a.dem', 'two.dem', 'three.dem']);
    expect(copiesOf('a')).toEqual([]);
    expect(onProjectFile).not.toHaveBeenCalled();
  });

  it('that is quiet and fails is logged by its own file', async () => {
    const window = openWindow();
    disk.files.set(A, project('a'));
    disk.files.set(B, project('b'));
    await window.session.loadProjectFile(A);
    window.session.markProjectDirty();
    holdWrites();
    const saving = window.session.saveProjectSession({ quiet: true });
    await writes(1);
    await window.session.loadProjectFile(B);
    disk.failHeld(new Error('the drive is gone'));
    expect(await saving).toBe(false);
    const failed = logFrontendEvent.mock.calls.map(([line]) => line).filter((line) => line.includes('could not save'));
    expect(failed).toEqual([expect.stringContaining(`could not save the project ${A}`)]);
  });

  it('is not started for a project replaced while its Save dialog was up', async () => {
    const window = openWindow();
    window.state.demos.push(demo('first'));
    window.session.markProjectDirty();
    pickSaveFile.mockImplementationOnce(async () => {
      await window.session.newSession({ quiet: true });
      return 'D:/p/first.dodstudio';
    });
    expect(await window.session.saveProjectSession()).toBe(false);
    expect(disk.files.size).toBe(0);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.SAVE_PROJECT_ERROR, 'error');
  });

  it('holds up no save of another project', async () => {
    const { session, state, release, saving } = await savingA();
    await session.loadProjectFile(B);
    const stuck = disk.holdWrite;
    disk.holdWrite = null;
    state.demos.push(demo('b2'));
    session.markProjectDirty();
    expect(await session.saveProjectSession()).toBe(true);
    expect(demosIn(B)).toEqual(['b.dem', 'b2.dem']);
    disk.holdWrite = stuck;
    release();
    await saving;
  });

  it('is in the project when that is opened again before it ends', async () => {
    const window = openWindow();
    disk.files.set(A, project('a'));
    await window.session.loadProjectFile(A);
    window.state.demos.push(demo('edit'));
    window.session.markProjectDirty();
    const release = holdWrites();
    const saving = window.session.saveProjectSession();
    await writes(1);
    const reopened = window.session.loadProjectFile(A);
    release();
    await saving;
    await reopened;
    expect(window.names()).toEqual(['a.dem', 'edit.dem']);
  });

  it('a first save that ends behind a new session says where it went', async () => {
    const window = openWindow();
    window.state.demos.push(demo('first'));
    window.session.markProjectDirty();
    pickSaveFile.mockResolvedValueOnce('D:/p/first.dodstudio');
    const release = holdWrites();
    const saving = window.session.saveProjectSession();
    await writes(1);
    await window.session.newSession({ quiet: true });
    release();
    await saving;
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.projectSavedToast('D:/p/first.dodstudio'), 'success');
    expect(window.onProjectFile).toHaveBeenCalledWith('D:/p/first.dodstudio');
  });

  it('that fails after another project opened is logged by its own file', async () => {
    const { session, saving } = await savingA();
    await session.loadProjectFile(B);
    disk.failHeld(new Error('the drive is gone'));
    pickSaveFile.mockResolvedValueOnce(null);
    await saving;
    const failed = logFrontendEvent.mock.calls.map(([line]) => line).filter((line) => line.includes('could not save'));
    expect(failed).toHaveLength(1);
    expect(failed[0]).toContain(`could not save the project ${A}`);
  });
});

/** A window with `a` open, asked to open `b`, whose read waits. */
async function openingB() {
  const window = openWindow();
  disk.files.set(A, project('a'));
  disk.files.set(B, project('b'));
  await window.session.loadProjectFile(A);
  let arrives;
  readProjectFile.mockImplementationOnce(() => new Promise((resolve) => { arrives = () => resolve(project('b')); }));
  const opening = window.session.openProject(B);
  await vi.waitFor(() => expect(arrives).toBeTypeOf('function'));
  return { ...window, opening, arrives };
}

describe('a project being read from a slow drive', () => {
  it('does not take the place of one a scan was started in meanwhile', async () => {
    const { names, scanning, opening, arrives } = await openingB();
    scanning.now = true;
    arrives();
    expect(await opening).toBe(false);
    expect(names()).toEqual(['a.dem']);
  });

  it('asks before it replaces an edit made meanwhile', async () => {
    const { session, names, opening, arrives } = await openingB();
    session.markProjectDirty();
    arrives();
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    clicks.get('#unsaved-changes-cancel-btn')();
    expect(await opening).toBe(false);
    expect(names()).toEqual(['a.dem']);
  });
});

describe('the open project, opened again on a slow drive', () => {
  /** A window with `a` open and being read again, an edit made meanwhile. */
  async function reopeningA() {
    const window = openWindow();
    disk.files.set(A, project('a'));
    await window.session.loadProjectFile(A);
    const asItWas = disk.files.get(A);
    let arrives;
    readProjectFile.mockImplementationOnce(() => new Promise((resolve) => { arrives = () => resolve(asItWas); }));
    const opening = window.session.openProject(A);
    await vi.waitFor(() => expect(arrives).toBeTypeOf('function'));
    window.state.demos.push(demo('edit'));
    window.session.markProjectDirty();
    return { ...window, opening, arrives };
  }

  it('has the edit saved at the prompt', async () => {
    const { names, opening, arrives } = await reopeningA();
    arrives();
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    await clicks.get('#unsaved-changes-save-btn')();
    expect(await opening).toBe(true);
    expect(names()).toEqual(['a.dem', 'edit.dem']);
  });

  it('has the edit saved with Ctrl+S, whatever the prompt is answered', async () => {
    const { session, names, opening, arrives } = await reopeningA();
    const release = holdWrites();
    const saving = session.saveProjectSession();
    await writes(1);
    arrives();
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    clicks.get('#unsaved-changes-discard-btn')();
    release();
    await saving;
    expect(await opening).toBe(true);
    expect(names()).toEqual(['a.dem', 'edit.dem']);
  });
});

it("Don't Save is asked for once", async () => {
  const { session, names } = openWindow();
  disk.files.set(A, project('a'));
  disk.files.set(B, project('b'));
  await session.loadProjectFile(A);
  session.markProjectDirty();
  const opening = session.openProject(B);
  await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
  clicks.get('#unsaved-changes-discard-btn')();
  expect(await opening).toBe(true);
  expect(names()).toEqual(['b.dem']);
});

describe('a save under way when the next project arrives', () => {
  it("that is the user's and then fails still has its edit asked about", async () => {
    const { session, names, opening, arrives } = await openingB();
    session.markProjectDirty();
    holdWrites();
    const saving = session.saveProjectSession();
    await writes(1);
    disk.failHeld(new Error('the drive is gone'));
    pickSaveFile.mockResolvedValueOnce(null);
    arrives();
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    await saving;
    clicks.get('#unsaved-changes-cancel-btn')();
    expect(await opening).toBe(false);
    expect(names()).toEqual(['a.dem']);
    expect(session.needsSavePrompt()).toBe(true);
  });

  /** `openingB`, with a change Studio made by itself being saved. */
  async function savingOwnChange() {
    const window = await openingB();
    const release = holdWrites();
    const saving = window.session.saveIfOnlyChange(async () => window.session.markProjectDirty());
    await writes(1);
    return { ...window, release, saving };
  }

  it("that is Studio's own asks nothing", async () => {
    const { names, opening, arrives, release, saving } = await savingOwnChange();
    arrives();
    expect(await opening).toBe(true);
    expect(modal.style.display).toBe('none');
    expect(names()).toEqual(['b.dem']);
    release();
    await saving;
  });

  it("that is Studio's own has a later edit asked about", async () => {
    const { session, names, opening, arrives, release, saving } = await savingOwnChange();
    session.markProjectDirty();
    arrives();
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    clicks.get('#unsaved-changes-cancel-btn')();
    expect(await opening).toBe(false);
    expect(names()).toEqual(['a.dem']);
    release();
    await saving;
  });

  it("that is Studio's own still lets a scan keep the project", async () => {
    const { names, scanning, opening, arrives, release, saving } = await savingOwnChange();
    scanning.now = true;
    arrives();
    expect(await opening).toBe(false);
    expect(names()).toEqual(['a.dem']);
    release();
    await saving;
  });
});

describe('a scan started while the unsaved-changes prompt is up', () => {
  it.each([
    ['another project', (session) => session.openProject(B)],
    ['a new session', (session) => session.newSession()],
  ])('keeps the project from %s', async (_, replace) => {
    const { session, names, scanning } = openWindow();
    disk.files.set(A, project('a'));
    disk.files.set(B, project('b'));
    await session.loadProjectFile(A);
    session.markProjectDirty();
    const replacing = replace(session);
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    scanning.now = true;
    clicks.get('#unsaved-changes-discard-btn')();
    await replacing;
    expect(names()).toEqual(['a.dem']);
  });
});

it('a scan started while the Open dialog is up keeps the project', async () => {
  const { session, names, scanning } = openWindow();
  disk.files.set(A, project('a'));
  disk.files.set(B, project('b'));
  await session.loadProjectFile(A);
  pickPath.mockImplementationOnce(async () => { scanning.now = true; return B; });
  await clicks.get('#load-project-btn')();
  expect(names()).toEqual(['a.dem']);
});

it('a scan started while the file picked with Ctrl+O is read keeps the project', async () => {
  const { session, names, scanning } = openWindow();
  disk.files.set(A, project('a'));
  await session.loadProjectFile(A);
  pickPath.mockResolvedValueOnce(B);
  readProjectFile.mockImplementationOnce(async () => { scanning.now = true; return project('b'); });
  await clicks.get('#load-project-btn')();
  expect(names()).toEqual(['a.dem']);
});

describe("a project's file changed outside this window", () => {
  const outside = () => disk.files.set(A, project('a', 'from_outside'));
  async function withA() {
    const window = openWindow();
    disk.files.set(A, project('a'));
    await window.session.loadProjectFile(A);
    return window;
  }
  const edit = ({ state, session }, name) => { state.demos.push(demo(name)); session.markProjectDirty(); };

  it('is kept beside it before the save replaces it, and the user is told', async () => {
    const window = await withA();
    outside();
    const theirs = disk.files.get(A);
    edit(window, 'mine');
    await window.session.saveProjectSession();
    expect(demosIn(A)).toEqual(['a.dem', 'mine.dem']);
    const [copy] = copiesOf('a');
    expect(disk.files.get(copy)).toBe(theirs);
    expect(showToast).toHaveBeenCalledWith(STRINGS.PROJECT_FILE.otherVersionToast(copy), 'warning', expect.any(Number));
  });

  it('saving again and again in one window keeps no copy', async () => {
    const window = await withA();
    for (const name of ['one', 'two', 'three']) {
      edit(window, name);
      await window.session.saveProjectSession();
    }
    expect(copiesOf('a')).toEqual([]);
  });

  it('is kept when it changed since a first save too', async () => {
    const window = openWindow();
    edit(window, 'a');
    pickSaveFile.mockResolvedValueOnce(A);
    await window.session.saveProjectSession();
    outside();
    edit(window, 'mine');
    await window.session.saveProjectSession();
    expect(copiesOf('a')).toHaveLength(1);
  });

  it.each([
    ['changed outside', outside, 1],
    ['deleted outside', () => disk.files.delete(A), 0],
  ])('two saves waiting together over one %s keep only the other version', async (how, change, copies) => {
    // Names no other test saves: this window's own writes are known by their text.
    const [one, two] = [`one ${how}`, `two ${how}`];
    const window = await withA();
    change();
    edit(window, one);
    const release = holdWrites();
    const first = window.session.saveProjectSession();
    await writes(1);
    edit(window, two);
    const second = window.session.saveProjectSession();
    release();
    await Promise.all([first, second]);
    expect(demosIn(A)).toEqual(['a.dem', `${one}.dem`, `${two}.dem`]);
    expect(copiesOf('a')).toHaveLength(copies);
  });

  it('is told apart from a save that raises the format', async () => {
    const said = () => showToast.mock.calls.map(([text]) => text);
    const window = await withA();
    outside();
    edit(window, 'mine');
    await window.session.saveProjectSession();
    expect(said().some((text) => text.startsWith('Updated:'))).toBe(false);
    vi.clearAllMocks();
    disk.files.set(A, JSON.stringify({ version: '0.12.0', demos: [] })); // saved by an older build
    edit(window, 'again');
    await window.session.saveProjectSession();
    expect(said().some((text) => text.startsWith('Updated:'))).toBe(true);
    expect(said().some((text) => text.includes('changed outside this window'))).toBe(true);
  });

  it('a file picked for a new session is the user\'s to replace', async () => {
    const window = await withA();
    await window.session.newSession({ quiet: true });
    outside();
    edit(window, 'new');
    pickSaveFile.mockResolvedValueOnce(A);
    await window.session.saveProjectSession();
    expect(copiesOf('a')).toEqual([]);
  });
});
