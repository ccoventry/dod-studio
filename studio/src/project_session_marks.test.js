// A capture batch's marks are only in the open project until it is saved: the
// backend hears when the file has them, or that they go with the project, so
// the next start doesn't make them again (batch_marks.js).
import { beforeEach, describe, expect, it, vi } from 'vitest';

const disk = vi.hoisted(() => ({ files: new Map(), refuses: false }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map((p) => disk.files.has(p))),
  readProjectFile: vi.fn(async (path) => disk.files.get(path)),
  writeProjectFile: vi.fn(async (path, text) => {
    if (disk.refuses) throw new Error('being used by another process');
    disk.files.set(path, text);
  }),
  defaultProjectsDir: vi.fn(async () => 'D:/p'),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
  batchMarksSaved: vi.fn(async () => {}),
}));
vi.mock('./moved_demos_dialog.js', () => ({ closeMovedDemosDialog: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn(async () => null) }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: () => {} }));
vi.mock('./master_pane.js', () => ({ clearCheckedPaths: () => {} }));
vi.mock('./nav.js', () => ({ switchNavTab: () => {} }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: () => {} }));
vi.mock('./project_open_progress.js', () => ({
  createProjectOpenProgress: () => ({ opening() {}, opened() {}, searching: () => () => {}, searched() {} }),
}));

const clicks = new Map();
const control = (selector) => ({ disabled: false, addEventListener: (type, fn) => { if (type === 'click') clicks.set(selector, fn); } });
const DISCARD = '#unsaved-changes-discard-btn';
const modal = { style: { display: 'none' } };
const controls = { '#unsaved-changes-modal': modal, [DISCARD]: control(DISCARD) };
globalThis.document = { querySelector: (selector) => controls[selector] ?? null };

const { createProjectSession } = await import('./project_session.js');
const { batchMarkedInProject, watchOpenedProjects } = await import('./batch_marks.js');
const { batchMarksSaved } = await import('./ipc_bridge.js');

const A = 'D:/p/a.dodstudio';
const B = 'D:/p/b.dodstudio';
const project = (name) => JSON.stringify({ version: '0.12.0', schema: 2, saveNeeds: 1, demos: [{ path: `D:/demos/${name}.dem`, name: `${name}.dem`, streaks: [] }], takeIndex: {} });
const settled = () => batchMarksSaved.mock.calls.flatMap(([ids]) => ids);

let session;
beforeEach(async () => {
  disk.files = new Map([[A, project('a')], [B, project('b')]]);
  disk.refuses = false;
  modal.style.display = 'none';
  const state = { demos: [], takeIndex: {} };
  session = createProjectSession({
    getDemos: () => state.demos,
    replaceDemos: (d) => { state.demos = d; },
    loadDemos: (d) => { state.demos = d; },
    getTakeIndex: () => state.takeIndex,
    setTakeIndex: (index) => { state.takeIndex = index; },
    getProjectTeams: () => null, setProjectTeams: () => {}, checkMissingDemos: async () => {}, refuseDuringScan: () => false, onProjectFile: vi.fn(),
  });
  await session.loadProjectFile(A);
  batchMarksSaved.mockClear();
  // A batch ends: capture_pane.js marks the project changed, then says so.
  session.markProjectDirty();
  batchMarkedInProject('session_a');
});

/** Answers the unsaved changes prompt with Don't Save once it shows. */
async function dontSave() {
  await vi.waitFor(() => expect(modal.style.display).toBe('flex'));
  clicks.get(DISCARD)();
}

describe('the marks of a batch in the open project', () => {
  it('wait for the save', async () => {
    expect(settled()).toEqual([]);
    await session.saveProjectSession();
    expect(settled()).toEqual(['session_a']);
  });

  it('still wait after a save that failed', async () => {
    disk.refuses = true;
    await session.saveProjectSession();
    expect(settled()).toEqual([]);
  });

  it('go with a project that is left without saving', async () => {
    const opening = session.openProject(B);
    await dontSave();
    expect(await opening).toBe(true);
    expect(settled()).toEqual(['session_a']);
  });

  it("stay after Don't Save on the way out, which something else can still stop", async () => {
    const answer = session.requestUnsavedChangesConfirmation({ closing: true });
    await dontSave();
    expect(await answer).toBe('discard');
    expect(settled()).toEqual([]); // close_guard.js gives them up as Studio ends
  });

  it('go with a new session', async () => {
    session.newSession();
    await dontSave();
    await vi.waitFor(() => expect(settled()).toEqual(['session_a']));
  });

  it('of an earlier batch are asked for once the project is the queue', async () => {
    const opened = vi.fn(async () => expect(session.isLoading()).toBe(false));
    watchOpenedProjects(opened);
    await session.loadProjectFile(B);
    await session.loadProjectFile(A, { quiet: true });
    watchOpenedProjects(async () => {});
    expect(opened.mock.calls).toEqual([[B]]);
  });

  it("stay when the project that would take its place can't be opened", async () => {
    disk.files.set(B, 'null');
    const opening = session.openProject(B);
    await dontSave();
    expect(await opening).toBeFalsy();
    expect(settled()).toEqual([]);
  });
});
