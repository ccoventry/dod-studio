// A queued demo's Split or Repair holds the project open (#2262): a job that
// ended after another project was opened, or a New Session started, scanned
// its pieces or repaired copy into that project and carried the old one's
// highlight work onto them. Open Project, Open Recent and an open from
// Explorer all come through openProject (or confirmReplaceProject, for Load
// Session and Rescan Recent Sessions); New Session through newSession.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(),
  readProjectFile: vi.fn(async () => JSON.stringify({ version: '0.12.0', demos: [] })),
  writeProjectFile: vi.fn(),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
  setProjectFolders: vi.fn(async () => {}),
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

// The controls a test clicks: their listeners, by selector.
const clicks = new Map();
const control = (selector) => ({
  disabled: false,
  addEventListener: (type, fn) => { if (type === 'click') clicks.set(selector, fn); },
});
const modal = { style: { display: 'none' } };
const controls = {
  '#unsaved-changes-modal': modal,
  '#unsaved-changes-discard-btn': control('#unsaved-changes-discard-btn'),
  '#unsaved-changes-cancel-btn': control('#unsaved-changes-cancel-btn'),
  '#load-project-btn': control('#load-project-btn'),
};
globalThis.document = { querySelector: (selector) => controls[selector] ?? null };

const { createProjectSession } = await import('./project_session.js');
const { readProjectFile } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { pickPath } = await import('./pick_path.js');
const { DEMO_JOB, beginDemoJob } = await import('./queue_demo_jobs.js');

const SPLIT_REFUSED = '"two_maps.dem" is being split or its maps are added: this project stays open until that ends.';
const REPAIR_REFUSED = '"damaged.dem" is being repaired or its repair is added: this project stays open until that ends.';

/** A session with a project open, unsaved work in it when `dirty`. */
function makeSession({ dirty = true } = {}) {
  const app = { replaceDemos: vi.fn(), loadDemos: vi.fn() };
  const session = createProjectSession({
    getDemos: () => [{ path: 'C:/demos/two_maps.dem', streaks: [] }],
    replaceDemos: app.replaceDemos,
    loadDemos: app.loadDemos,
    getTakeIndex: () => ({}),
    setTakeIndex: () => {},
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
  });
  if (dirty) session.markProjectDirty();
  return { app, session };
}

// Every job a test began, ended after it so the next starts with none.
let ends = [];
const begin = (path, kind) => { ends.push(beginDemoJob(path, kind)); };

beforeEach(() => {
  vi.clearAllMocks();
  clicks.clear();
  modal.style.display = 'none';
});

afterEach(() => {
  ends.forEach((end) => end());
  ends = [];
});

describe('while a queued demo is being split or repaired', () => {
  it('openProject (Open Recent, Explorer) refuses before the unsaved prompt, reads nothing and says why', async () => {
    begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    const { app, session } = makeSession();
    expect(await session.openProject('D:/p/other.dodstudio')).toBe(false);
    expect(readProjectFile).not.toHaveBeenCalled();
    expect(app.loadDemos).not.toHaveBeenCalled();
    expect(modal.style.display).toBe('none');
    expect(showToast).toHaveBeenCalledExactlyOnceWith(SPLIT_REFUSED, 'warning', 8000);
  });

  it('refuses with nothing unsaved too, where no prompt would have stopped it', async () => {
    begin('C:/demos/damaged.dem', DEMO_JOB.REPAIR);
    const { app, session } = makeSession({ dirty: false });
    expect(await session.openProject('D:/p/other.dodstudio')).toBe(false);
    expect(app.loadDemos).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledExactlyOnceWith(REPAIR_REFUSED, 'warning', 8000);
  });

  it('confirmReplaceProject says no, which stops Load Session and Rescan Recent Sessions', async () => {
    begin('C:/demos/damaged.dem', DEMO_JOB.REPAIR);
    expect(await makeSession().session.confirmReplaceProject()).toBe(false);
    expect(modal.style.display).toBe('none');
  });

  it('New Session leaves the project open, with no prompt, and says why', async () => {
    begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    const { app, session } = makeSession({ dirty: false });
    await session.newSession();
    expect(app.replaceDemos).not.toHaveBeenCalled();
    expect(modal.style.display).toBe('none');
    expect(showToast).toHaveBeenCalledExactlyOnceWith(SPLIT_REFUSED, 'warning', 8000);
  });

  it('counts the demos when several have jobs, a demo with two jobs once', async () => {
    begin('C:/demos/a.dem', DEMO_JOB.SPLIT);
    begin('C:/demos/b.dem', DEMO_JOB.REPAIR);
    begin('C:/DEMOS/B.dem', DEMO_JOB.SPLIT);
    await makeSession().session.newSession();
    expect(showToast).toHaveBeenCalledExactlyOnceWith(
      '2 demos are being split or repaired: this project stays open until that ends.', 'warning', 8000);
  });

  it('a quiet New Session, Rescan Recent Sessions putting back its blank queue, still runs', async () => {
    begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    const { app, session } = makeSession();
    await session.newSession({ quiet: true });
    expect(app.replaceDemos).toHaveBeenCalledWith([]);
  });

  // Rescan Recent Sessions' own opens: it asked before it began, and it
  // starts no job meanwhile (refuseDemoJobDuringRescan). Guarding these
  // would stop every run that met a job without a word.
  it("a quiet open, and Rescan Recent's reopen, still load while a job runs", async () => {
    begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    const { app, session } = makeSession();
    await session.loadProjectFile('D:/p/a.dodstudio', { quiet: true });
    expect(readProjectFile).toHaveBeenLastCalledWith('D:/p/a.dodstudio');
    await session.loadProjectFile('D:/p/prior.dodstudio', { rescanOffer: false });
    expect(readProjectFile).toHaveBeenLastCalledWith('D:/p/prior.dodstudio');
    expect(readProjectFile).toHaveBeenCalledTimes(2);
    expect(app.loadDemos).toHaveBeenCalledTimes(2);
    expect(showToast).not.toHaveBeenCalledWith(SPLIT_REFUSED, 'warning', 8000);
  });
});

describe('a job that starts while the replace waits on the user (Split all, Repair all)', () => {
  it('stops openProject after Don\'t Save', async () => {
    const { app, session } = makeSession();
    const opened = session.openProject('D:/p/other.dodstudio');
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    clicks.get('#unsaved-changes-discard-btn')();
    expect(await opened).toBe(false);
    expect(readProjectFile).not.toHaveBeenCalled();
    expect(app.loadDemos).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledExactlyOnceWith(SPLIT_REFUSED, 'warning', 8000);
  });

  it('stops New Session after Don\'t Save', async () => {
    const { app, session } = makeSession();
    const started = session.newSession();
    await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
    begin('C:/demos/damaged.dem', DEMO_JOB.REPAIR);
    clicks.get('#unsaved-changes-discard-btn')();
    await started;
    expect(app.replaceDemos).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledExactlyOnceWith(REPAIR_REFUSED, 'warning', 8000);
  });

  it('stops Load Session after its file dialog', async () => {
    const { app } = makeSession({ dirty: false });
    pickPath.mockImplementationOnce(async () => {
      begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
      return 'D:/p/other.dodstudio';
    });
    await clicks.get('#load-project-btn')();
    expect(pickPath).toHaveBeenCalledOnce();
    expect(readProjectFile).not.toHaveBeenCalled();
    expect(app.loadDemos).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledExactlyOnceWith(SPLIT_REFUSED, 'warning', 8000);
  });
});

describe('once every job has ended', () => {
  it('openProject goes ahead and opens the project', async () => {
    begin('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    ends.pop()();
    const { app, session } = makeSession({ dirty: false });
    expect(await session.openProject('D:/p/other.dodstudio')).toBe(true);
    expect(readProjectFile).toHaveBeenCalledWith('D:/p/other.dodstudio');
    expect(app.loadDemos).toHaveBeenCalled();
  });

  it('New Session goes ahead and empties the queue', async () => {
    begin('C:/demos/damaged.dem', DEMO_JOB.REPAIR);
    ends.pop()();
    const { app, session } = makeSession({ dirty: false });
    await session.newSession();
    expect(app.replaceDemos).toHaveBeenCalledWith([]);
  });

  it('Load Session goes ahead after its file dialog', async () => {
    const { app } = makeSession({ dirty: false });
    pickPath.mockResolvedValueOnce('D:/p/other.dodstudio');
    await clicks.get('#load-project-btn')();
    expect(readProjectFile).toHaveBeenCalledWith('D:/p/other.dodstudio');
    expect(app.loadDemos).toHaveBeenCalled();
  });
});
