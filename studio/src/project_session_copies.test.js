// Opening a project asks about demos that are copies of others (#1963), and
// the ones the user kept are saved in the project file.

import { describe, it, expect, vi } from 'vitest';

const file = vi.hoisted(() => ({ text: '' }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map(() => true)),
  readProjectFile: vi.fn(async () => file.text),
  writeProjectFile: vi.fn(async (_path, text) => { file.text = text; }),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
  setProjectFolders: vi.fn(async () => {}),
  renameProject: vi.fn(async () => {}),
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
const { CURRENT_SCHEMA } = await import('./project_migrations.js');
const { demoOf, highlightOf } = await import('./test_fixtures/recording_copies.js');
const { streakUid } = await import('./take_index.js');

function make(over = {}) {
  const t = { demos: [], kept: undefined, order: [] };
  t.session = createProjectSession({
    getDemos: () => t.demos,
    replaceDemos: (d) => { t.demos = d; },
    loadDemos: (d) => { t.demos = d; },
    getTakeIndex: () => ({}),
    setTakeIndex: () => {},
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => { t.order.push('missing'); },
    offerRescan: async () => { t.order.push('rescan'); },
    offerCopies: async () => { t.order.push(`copies, ${t.demos.length} demo, kept ${t.kept}`); },
    getKeptCopies: () => t.kept,
    setKeptCopies: (raw) => { t.kept = raw; },
    ...over,
  });
  return t;
}
const project = (extra = {}) => JSON.stringify({ version: '0.12.0', schema: CURRENT_SCHEMA, saveNeeds: 1, demos: [demoOf('a', [1])], ...extra });

describe('copies of one recording in a project', () => {
  it('are asked about once the demos and the kept ones are loaded, after the missing check and the rescan', async () => {
    file.text = project({ keptCopies: ['key-b'] });
    const t = make();
    await t.session.loadProjectFile('D:/p/a.dodstudio');
    expect(t.order).toEqual(['missing', 'rescan', 'copies, 1 demo, kept key-b']);
  });

  it('are not asked about in a quiet open', async () => {
    file.text = project();
    const t = make();
    await t.session.loadProjectFile('D:/p/a.dodstudio', { quiet: true });
    expect(t.order.some((o) => o.startsWith('copies'))).toBe(false);
  });

  it('a new session starts with none kept', async () => {
    file.text = project({ keptCopies: ['key-a'] });
    const t = make();
    await t.session.loadProjectFile('D:/p/a.dodstudio');
    expect(t.kept).toEqual(['key-a']);
    await t.session.newSession({ quiet: true });
    expect(t.kept ?? null).toBeNull();
  });

  it('the first project\'s switch to .dodstudio is dropped when another was opened over its question', async () => {
    file.text = project();
    const offerConvert = vi.fn(async () => null);
    const t = make({
      offerConvert,
      offerCopies: async () => { if (t.opened) return; t.opened = true; await t.session.loadProjectFile('D:/p/b.dodstudio'); },
    });
    await t.session.loadProjectFile('D:/p/a.json');
    expect(offerConvert.mock.calls).toEqual([['D:/p/b.dodstudio']]);
  });

  it('a no is saved without the user saving, and read back; nothing is written when there is none', async () => {
    file.text = project();
    const t = make();
    await t.session.loadProjectFile('D:/p/a.dodstudio');
    await t.session.saveIfOnlyChange(async () => { t.kept = ['key-a']; t.session.markProjectDirty(); });
    expect(JSON.parse(file.text).keptCopies).toEqual(['key-a']);
    expect(t.session.needsSavePrompt()).toBe(false);
    const again = make();
    await again.session.loadProjectFile('D:/p/a.dodstudio');
    expect(again.kept).toEqual(['key-a']);
    await again.session.saveIfOnlyChange(async () => { again.kept = undefined; again.session.markProjectDirty(); });
    expect(JSON.parse(file.text)).not.toHaveProperty('keptCopies');
  });
});

describe('what a scan fills in by itself (#1972)', () => {
  it('is written by Save, and asked about by nothing', async () => {
    file.text = project();
    const t = make();
    const { session } = t;
    await session.loadProjectFile('D:/p/a.dodstudio');
    t.demos[0].file_tail = 'e1';
    session.noteOwnChange();
    expect(session.needsSavePrompt()).toBe(false);
    expect(JSON.parse(file.text).demos[0].file_tail).toBeUndefined();
    await session.saveProjectSession();
    expect(JSON.parse(file.text).demos[0].file_tail).toBe('e1');
    // Once: the next Save has nothing to write.
    file.text = 'untouched';
    await session.saveProjectSession();
    expect(file.text).toBe('untouched');
  });

  it('takes of highlights a rescan set aside stay in the project file', async () => {
    file.text = project();
    const aside = highlightOf(2, { notes: 'n' });
    const uid = streakUid(demoOf('a', [1]).path, aside);
    const t = make({ getTakeIndex: () => ({ 'sess/chain_01_b0': [uid] }) });
    await t.session.loadProjectFile('D:/p/a.dodstudio');
    t.demos[0].setAside = [aside];
    t.session.markProjectDirty();
    await t.session.saveProjectSession();
    expect(JSON.parse(file.text).takeIndex).toEqual({ 'sess/chain_01_b0': [uid] });
  });
});

describe('noteSaved, for a scan that left out every demo it added', () => {
  const opened = async () => {
    file.text = project();
    const t = make();
    await t.session.loadProjectFile('D:/p/a.dodstudio');
    return t;
  };

  it('puts a saved project back to saved when the marks are all the caller\'s', async () => {
    const { session } = await opened();
    const takeBack = session.noteSaved();
    session.markProjectDirty();
    session.markProjectDirty();
    expect(session.needsSavePrompt()).toBe(true);
    takeBack(2);
    expect(session.needsSavePrompt()).toBe(false);
  });

  it('leaves it unsaved when something else changed meanwhile, or it was unsaved before', async () => {
    const { session } = await opened();
    const takeBack = session.noteSaved();
    [1, 2, 3].forEach(() => session.markProjectDirty());
    takeBack(2);
    expect(session.needsSavePrompt()).toBe(true);
    const again = session.noteSaved();
    session.markProjectDirty();
    again(1);
    expect(session.needsSavePrompt()).toBe(true);
  });

  it('leaves it unsaved when it was saved meanwhile: that file has the demo that then left', async () => {
    const { session } = await opened();
    const takeBack = session.noteSaved();
    session.markProjectDirty();
    expect(await session.saveProjectSession({ quiet: true })).toBe(true);
    session.markProjectDirty();
    takeBack(2);
    expect(session.needsSavePrompt()).toBe(true);
  });

  it('a save still writing when the marks go back ends unsaved', async () => {
    const { session } = await opened();
    const takeBack = session.noteSaved();
    session.markProjectDirty();
    const { writeProjectFile } = await import('./ipc_bridge.js');
    let written;
    writeProjectFile.mockImplementationOnce(() => new Promise((resolve) => { written = resolve; }));
    const saving = session.saveProjectSession({ quiet: true });
    await vi.waitFor(() => expect(written).toBeTruthy());
    session.markProjectDirty();
    takeBack(2);
    written();
    await saving;
    expect(session.needsSavePrompt()).toBe(true);
  });

  it('does nothing to a project opened or started meanwhile', async () => {
    for (const other of [(s) => s.loadProjectFile('D:/p/b.dodstudio'), (s) => s.newSession({ quiet: true })]) {
      const t = await opened();
      const takeBack = t.session.noteSaved();
      await other(t.session);
      t.demos = [demoOf('mine', [3])];
      t.session.markProjectDirty();
      takeBack(1);
      expect(t.session.needsSavePrompt()).toBe(true);
    }
  });
});
