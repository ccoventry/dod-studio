// A quiet open (Rescan Recent Sessions working through each session, #1663)
// never asks to switch a .json project to .dodstudio: the question would stop
// the batch, and a switch renames the session the batch is about to save.

import { describe, it, expect, vi } from 'vitest';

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

function make() {
  let demos = [];
  const offerConvert = vi.fn(async () => null);
  const session = createProjectSession({
    getDemos: () => demos,
    replaceDemos: (d) => { demos = d; },
    loadDemos: (d) => { demos = d; },
    getTakeIndex: () => ({}),
    setTakeIndex: () => {},
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
    offerConvert,
  });
  return { session, offerConvert };
}

describe('opening a .json project', () => {
  it('quietly, for Rescan Recent Sessions, never asks to switch it to .dodstudio', async () => {
    const { session, offerConvert } = make();
    expect(await session.loadProjectFile('D:/p/old.json', { quiet: true })).toBe(true);
    expect(offerConvert).not.toHaveBeenCalled();
    expect(session.currentPath()).toBe('D:/p/old.json');
  });

  it('by hand, still asks', async () => {
    const { session, offerConvert } = make();
    expect(await session.loadProjectFile('D:/p/old.json')).toBe(true);
    expect(offerConvert).toHaveBeenCalledWith('D:/p/old.json');
  });
});
