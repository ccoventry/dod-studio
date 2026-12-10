// Look again asks nothing about a project that is being replaced (#1964):
// isOpening() covers the whole open, and the list of moved demos closes.

import { describe, it, expect, vi, beforeEach } from 'vitest';

// What the open line is told the number of missing demos with.
const lookingFor = vi.hoisted(() => () => {});

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map(() => true)),
  readProjectFile: vi.fn(async () => JSON.stringify({ version: '0.12.0', demos: [] })),
  writeProjectFile: vi.fn(async () => {}),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./moved_demos_dialog.js', () => ({ closeMovedDemosDialog: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./dialog_wait.js', () => ({ whileDialogOpens: (open) => open() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: () => {} }));
vi.mock('./master_pane.js', () => ({ clearCheckedPaths: () => {} }));
vi.mock('./nav.js', () => ({ switchNavTab: () => {} }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: () => {} }));
vi.mock('./queue_filters.js', () => ({ dropOtherPlayersSavedStreaks: () => false }));
vi.mock('./project_open_progress.js', () => ({
  createProjectOpenProgress: () => ({ opening() {}, opened() {}, searching: () => lookingFor, searched() {} }),
}));

globalThis.document = { querySelector: () => null };

const { createProjectSession } = await import('./project_session.js');
const { closeMovedDemosDialog } = await import('./moved_demos_dialog.js');

function make(demos = []) {
  const offerConvert = vi.fn(async () => null);
  const checkMissingDemos = vi.fn(async () => {});
  const session = createProjectSession({
    getDemos: () => demos,
    replaceDemos: (d) => { demos = d; },
    loadDemos: (d) => { demos = d; },
    getTakeIndex: () => ({}),
    setTakeIndex: () => {},
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos,
    offerConvert,
  });
  return { session, offerConvert, checkMissingDemos };
}

beforeEach(() => vi.clearAllMocks());

describe('a project being opened', () => {
  it('counts as opening until its last question is answered', async () => {
    const { session, offerConvert } = make();
    let answer;
    offerConvert.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    expect(session.isOpening()).toBe(false);
    const open = session.loadProjectFile('D:/p/old.json');
    await vi.waitFor(() => expect(offerConvert).toHaveBeenCalled());
    expect(session.isOpening()).toBe(true);
    answer(null);
    await open;
    expect(session.isOpening()).toBe(false);
  });

  it('tells its own line how many missing demos are looked for', async () => {
    const { session, checkMissingDemos } = make();
    await session.loadProjectFile('D:/p/a.dodstudio');
    expect(checkMissingDemos.mock.calls[0][2].onSearch).toBe(lookingFor);
  });

  it('closes the list of moved demos of the project it replaces, as New Session does', async () => {
    const { session } = make();
    await session.loadProjectFile('D:/p/a.dodstudio');
    expect(closeMovedDemosDialog).toHaveBeenCalledTimes(1);
    await session.newSession({ quiet: true });
    expect(closeMovedDemosDialog).toHaveBeenCalledTimes(2);
  });

  // The unsaved-changes question is answered with Cancel by asking it again.
  it.each([
    ['New Session', (session) => session.newSession()],
    ['Open', (session) => session.openProject('D:/p/b.dodstudio')],
  ])('%s cancelled at the unsaved-changes question leaves the list open', async (_, start) => {
    const { session } = make([{ path: 'a.dem', streaks: [] }]);
    session.markProjectDirty();
    expect(session.needsSavePrompt()).toBe(true);
    const started = start(session);
    await Promise.resolve();
    session.requestUnsavedChangesConfirmation();
    await started;
    expect(closeMovedDemosDialog).not.toHaveBeenCalled();
  });
});
