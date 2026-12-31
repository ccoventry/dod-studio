// A project's own settings through the session (#1085, build plan step 4):
// an old project gets Configuration's copied in once and saved with it, a
// project with its own settings resolves to them without touching the form,
// and an edit in Configuration reaches the open project until the Project
// settings page exists.

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(async (paths) => paths.map((p) => p === 'D:/p/movie.dodstudio')),
  readProjectFile: vi.fn(),
  writeProjectFile: vi.fn(async () => {}),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
  setProjectFolders: vi.fn(async () => {}),
  renameProject: vi.fn(async () => {}),
  findInstalls: vi.fn(async () => []),
  getAppVersion: vi.fn(async () => '0.12.0'),
  // The backend keeps the first snapshot it is given (project_settings_snapshot.rs).
  keepProjectSettingsSnapshot: vi.fn(async (snapshot) => {
    const taken = !globalThis.__keptSnapshot;
    if (taken) globalThis.__keptSnapshot = snapshot;
    return { snapshot: globalThis.__keptSnapshot, taken };
  }),
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(async () => true) }));
vi.mock('./install_picker.js', () => ({ installText: (install) => install.name, switchInstall: vi.fn(async () => true) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn() }));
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
const snapshots = await import('./project_settings_snapshot.js');
const settings = await import('./project_settings.js');
const ipc = await import('./ipc_bridge.js');
const { pickSaveFile } = await import('./pick_path.js');
const { showToast } = await import('./toast.js');
const { themedConfirm } = await import('./themed_confirm.js');
const { switchInstall } = await import('./install_picker.js');

const PATH = 'D:/p/movie.dodstudio';
const PRE = 'D:/Steam/steamapps/common/Half-Life - PRE-Anniversary for Movies/hl.exe';

// The Configuration form, as settings_sync.js's reader returns it.
let form;
const appForm = (extra = {}) => ({
  capture_mode: 'frame_sequence', resolution_width: 1920, resolution_height: 1080, capture_fps: 120,
  clip_name_template: '{player}', target_drives: ['E:/captures'], render_export_dirs: [], hl_path: PRE,
  init_commands: ['mirv_fov 90'], custom_commands: [], ...extra,
});

function projectText(extra = {}) {
  return JSON.stringify({ version: '0.12.0', demos: [{ path: 'C:/demos/a.dem', name: 'a.dem', streaks: [] }], ...extra });
}

function openSession(text, app = {}) {
  let demos = [];
  const session = createProjectSession({
    getDemos: () => demos,
    replaceDemos: (d) => { demos = d; },
    loadDemos: (d) => { demos = d; },
    getTakeIndex: () => ({}),
    setTakeIndex: () => {},
    getProjectTeams: () => null,
    setProjectTeams: () => {},
    checkMissingDemos: async () => {},
    ...app,
  });
  ipc.readProjectFile.mockResolvedValue(text);
  return session;
}

const lastWritten = () => JSON.parse(ipc.writeProjectFile.mock.calls.at(-1)[1]);

beforeEach(() => {
  form = appForm();
  settings.setFormReader(() => form);
  settings.loadPcId('pc-a');
  ipc.writeProjectFile.mockClear();
  vi.mocked(showToast).mockClear();
  snapshots.resetSnapshotForTests();
  globalThis.__keptSnapshot = undefined;
});

describe('a project made before #1085', () => {
  it('gets Configuration\'s settings copied in, and the save writes them', async () => {
    const session = openSession(projectText());
    await session.openProject(PATH);
    session.markProjectDirty();
    expect(await session.saveProjectSession()).toBe(true);
    const saved = lastWritten();
    expect(saved.schema).toBe(3);
    expect(saved.settings.picture).toMatchObject({ width: 1920, height: 1080, captureMode: 'frame_sequence' });
    expect(saved.settings.folders['pc-a'].destinations).toEqual(['E:/captures']);
    expect(saved.settings.install.madeWith.hlExe).toBe(PRE);
  });

  it('says so in the one-time summary', async () => {
    const session = openSession(projectText());
    await session.openProject(PATH);
    session.markProjectDirty();
    await session.saveProjectSession();
    const toasts = vi.mocked(showToast).mock.calls.map(([text]) => text);
    expect(toasts.some((t) => t.startsWith('Updated:') && t.includes('copied from Configuration'))).toBe(true);
  });

  it('captures as before: everything resolves to the form', async () => {
    const session = openSession(projectText());
    await session.openProject(PATH);
    expect(settings.effectiveSettings(appForm())).toEqual(appForm());
  });

  it('does not mark the project unsaved just by opening', async () => {
    const session = openSession(projectText());
    await session.openProject(PATH);
    expect(session.needsSavePrompt()).toBe(false);
  });
});

describe('a project made before #1085, with the snapshot taken (decision 6)', () => {
  // Configuration set up for another movie after the snapshot was taken.
  const otherMovie = () => appForm({ resolution_width: 2560, resolution_height: 1440, target_drives: ['F:/other'] });

  it('takes the snapshot, not Configuration as it is when it opens', async () => {
    await settings.startProjectSettings();
    form = otherMovie();
    const session = openSession(projectText());
    await session.openProject(PATH);
    expect(settings.effectiveSetting('resolution_width', 2560)).toBe(1920);
    expect(settings.effectiveSetting('target_drives', ['F:/other'])).toEqual(['E:/captures']);
    expect(session.needsSavePrompt()).toBe(false);
    session.markProjectDirty();
    await session.saveProjectSession();
    const saved = lastWritten();
    expect(saved.settings.picture).toMatchObject({ width: 1920, height: 1080 });
    expect(saved.settings.folders).toEqual({ 'pc-a': { destinations: ['E:/captures'], exports: [] } });
    expect(saved.settings.install.madeWith.hlExe).toBe(PRE);
  });

  it('uses a snapshot still being kept when a project opens at once (a fresh install)', async () => {
    settings.startProjectSettings();
    const session = openSession(projectText());
    await session.openProject(PATH);
    expect(ipc.keepProjectSettingsSnapshot).toHaveBeenCalled();
    expect(settings.effectiveSetting('resolution_width', 1)).toBe(1920);
  });

  it('opens nothing of the project while the snapshot is still being kept, then its name and its demos in one turn', async () => {
    let kept;
    vi.mocked(ipc.keepProjectSettingsSnapshot).mockImplementationOnce((snapshot) => new Promise((resolve) => {
      kept = () => resolve({ snapshot, taken: true });
    }));
    settings.startProjectSettings();
    const seen = [];
    const session = openSession(projectText(), {
      setTakeIndex: () => { seen.push('opened'); queueMicrotask(() => seen.push('the next turn')); },
      loadDemos: () => seen.push('demos in'),
    });
    const opening = session.openProject(PATH);
    await vi.waitFor(() => expect(kept).toBeTypeOf('function'));
    await new Promise((resolve) => { setTimeout(resolve); });
    expect(seen).toEqual([]);
    kept();
    await opening;
    // A demo added under the new name while the last project's queue was still there would be lost.
    expect(seen).toEqual(['opened', 'demos in', 'the next turn']);
  });

  it('gives every older project the same settings, whichever opens first', async () => {
    await settings.startProjectSettings();
    const session = openSession(projectText());
    form = otherMovie();
    await session.openProject(PATH);
    form = appForm({ resolution_width: 800 });
    await session.openProject(PATH);
    expect(settings.effectiveSetting('resolution_width', 800)).toBe(1920);
  });

  it('keeps the snapshot another window took first', async () => {
    globalThis.__keptSnapshot = snapshots.snapshotFromForm(appForm({ capture_fps: 60 }), { takenAt: '2026-11-01T12:00:00.000Z', schema: 3 });
    await settings.startProjectSettings();
    const session = openSession(projectText());
    await session.openProject(PATH);
    expect(settings.effectiveSetting('capture_fps', 120)).toBe(60);
  });

  it('names the day of the snapshot in the one-time summary and the log', async () => {
    globalThis.__keptSnapshot = snapshots.snapshotFromForm(appForm(), { takenAt: '2026-11-11T18:00:00.000Z', appVersion: '0.12.0', schema: 3 });
    await settings.startProjectSettings();
    const session = openSession(projectText());
    await session.openProject(PATH);
    session.markProjectDirty();
    await session.saveProjectSession();
    const toasts = vi.mocked(showToast).mock.calls.map(([text]) => text);
    expect(toasts.some((t) => t.includes('the ones Configuration had on November 11, 2026, the same for every older project'))).toBe(true);
    const lines = vi.mocked(ipc.logFrontendEvent).mock.calls.map(([line]) => line);
    expect(lines.some((l) => l.includes('took the snapshot of Configuration taken 2026-11-11T18:00:00.000Z by 0.12.0'))).toBe(true);
    expect(lines.some((l) => l.includes('settings from the snapshot taken 2026-11-11T18:00:00.000Z'))).toBe(true);
  });

  it('leaves a project with its own settings alone', async () => {
    await settings.startProjectSettings();
    const session = openSession(projectText({ schema: 3, settings: { picture: { width: 640 } } }));
    await session.openProject(PATH);
    expect(settings.effectiveSetting('resolution_width', 1920)).toBe(640);
  });
});

describe('a project with its own settings', () => {
  const own = { picture: { width: 2560, height: 1440 }, clipNames: { template: '{map}' } };

  it('resolves to them while the form keeps the app\'s', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    expect(settings.effectiveSetting('resolution_width', 1920)).toBe(2560);
    expect(settings.effectiveSetting('clip_name_template', '{player}')).toBe('{map}');
    expect(form.resolution_width).toBe(1920);
  });

  it('starts the game at its size', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    expect(settings.withProjectLaunchSize({ game_path: PRE })).toEqual({ game_path: PRE, resolution_width: 2560, resolution_height: 1440 });
    expect(settings.withProjectLaunchSize({ resolution_width: 800, resolution_height: 600 }))
      .toEqual({ resolution_width: 800, resolution_height: 600 });
  });

  it('takes a Configuration edit, unsaved until the project is saved', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    form = appForm({ capture_fps: 300 });
    settings.noteFormSaved(form);
    expect(session.needsSavePrompt()).toBe(true);
    expect(settings.effectiveSetting('capture_fps', 120)).toBe(300);
    await session.saveProjectSession();
    expect(lastWritten().settings.picture).toEqual({ width: 2560, height: 1440, captureFps: 300 });
  });

  it('takes a folder added to or removed from Configuration\'s list, which is changed in place', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    const folders = form.render_export_dirs;
    const used = () => settings.effectiveSetting('render_export_dirs', []);
    folders.push('E:/clips');
    settings.noteFormSaved(form);
    expect(used()).toEqual(['E:/clips']);
    expect(session.needsSavePrompt()).toBe(true);
    folders.push('F:/clips');
    settings.noteFormSaved(form);
    folders.splice(0, 1);
    settings.noteFormSaved(form);
    expect(used()).toEqual(['F:/clips']);
  });

  it('is unaffected by a settings save that changed none of its settings', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    settings.noteFormSaved(appForm({ notify_error: false }));
    expect(session.needsSavePrompt()).toBe(false);
  });

  it('is gone after New Session: everything resolves to the form again', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    await session.newSession();
    expect(settings.effectiveSetting('resolution_width', 1920)).toBe(1920);
    expect(settings.withProjectLaunchSize(null)).toBe(null);
  });
});

describe('the "made with" question', () => {
  const POST = 'D:/Steam/steamapps/common/Half-Life - POST-Anniversary for Movies/hl.exe';
  const madeWithPost = projectText({ schema: 3, settings: { install: { madeWith: { name: 'POST', hlExe: POST } } } });

  beforeEach(() => {
    vi.mocked(ipc.findInstalls).mockResolvedValue([{ name: 'POST', hl_exe: POST }]);
    vi.mocked(themedConfirm).mockClear();
    vi.mocked(switchInstall).mockClear();
  });

  it('is asked, and Switch works, though the switch to .dodstudio saved the project', async () => {
    const session = openSession(madeWithPost, {
      offerConvert: async () => { session.markProjectDirty(); return 'D:/p/renamed.dodstudio'; },
    });
    await session.openProject(PATH);
    expect(ipc.writeProjectFile).toHaveBeenCalled();
    expect(switchInstall).toHaveBeenCalledWith(POST);
  });

  it('is answered for the project it was about: a save meanwhile keeps it, New Session drops it', async () => {
    let session;
    vi.mocked(themedConfirm).mockImplementationOnce(async () => {
      session.markProjectDirty();
      await session.saveProjectSession();
      return true;
    });
    session = openSession(madeWithPost);
    await session.openProject(PATH);
    expect(switchInstall).toHaveBeenCalledTimes(1);

    vi.mocked(themedConfirm).mockImplementationOnce(async () => {
      await session.newSession({ quiet: true });
      return true;
    });
    await session.openProject(PATH);
    expect(switchInstall).toHaveBeenCalledTimes(1);
  });
});

describe('the folders of its own, for the backend (#1529)', () => {
  const folders = (destinations, exports = []) => ({ 'pc-a': { destinations, exports }, 'pc-b': { destinations: ['X:/other-pc'], exports: [] } });
  const sent = () => vi.mocked(ipc.setProjectFolders).mock.calls;

  beforeEach(async () => {
    await settings.startProjectSettings();
    vi.mocked(ipc.setProjectFolders).mockClear();
  });

  it('are sent as it opens, this PC\'s only, and taken back by New Session', async () => {
    const session = openSession(projectText({ schema: 3, settings: { folders: folders(['E:/own'], ['F:/clips']) } }));
    await session.openProject(PATH);
    expect(sent()).toEqual([[PATH, ['E:/own'], ['F:/clips']]]);
    await session.newSession();
    expect(sent().at(-1)).toEqual([null, [], []]);
  });

  it('are sent as none for a project that uses Configuration\'s', async () => {
    const session = openSession(projectText({ schema: 3, settings: { picture: { width: 640 } } }));
    await session.openProject(PATH);
    expect(sent()).toEqual([[PATH, [], []]]);
  });

  it('follow an edit once it settles, not at each key', async () => {
    const session = openSession(projectText({ schema: 3, settings: { folders: folders(['E:/own']) } }));
    await session.openProject(PATH);
    vi.mocked(ipc.setProjectFolders).mockClear();
    vi.useFakeTimers();
    try {
      for (const typed of ['G:/', 'G:/c', 'G:/caps']) settings.noteFormSaved(appForm({ target_drives: [typed] }));
      expect(sent()).toEqual([]);
      vi.runAllTimers();
      expect(sent()).toEqual([[PATH, ['G:/caps'], []]]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('name a project whose first save failed, each its own', async () => {
    const first = settings.createProjectSettings({ markDirty: () => {} });
    vi.useFakeTimers();
    try {
      for (let i = 0; i < 2; i += 1) {
        first.clear();
        first.toSave();
        vi.runAllTimers();
      }
    } finally {
      vi.useRealTimers();
    }
    const keys = sent().filter(([key]) => key).map(([key]) => key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).not.toBe(keys[1]);
    first.clear();
  });
});

describe('the name of the open project, for its renders', () => {
  const NEW = 'D:/p/new.dodstudio';
  const own = { folders: { 'pc-a': { destinations: ['E:/own'], exports: ['F:/clips'] } } };
  const sent = () => vi.mocked(ipc.setProjectFolders).mock.calls;
  const renamed = () => vi.mocked(ipc.renameProject).mock.calls;

  beforeEach(async () => {
    await settings.startProjectSettings();
    vi.mocked(ipc.setProjectFolders).mockClear();
    vi.mocked(ipc.renameProject).mockClear();
  });

  /** A session with a demo in it and no file yet, saved to NEW. */
  async function savedAsNew() {
    vi.mocked(pickSaveFile).mockResolvedValueOnce(NEW);
    const session = openSession('', { getDemos: () => [{ path: 'C:/demos/a.dem', name: 'a.dem', streaks: [] }] });
    await session.newSession({ quiet: true });
    session.markProjectDirty();
    expect(await session.saveProjectSession()).toBe(true);
    return session;
  }

  it('is its file once the first save wrote it, for what was queued before too', async () => {
    await savedAsNew();
    expect(sent().at(-1)).toEqual([NEW, ['E:/captures'], []]);
    expect(renamed()).toHaveLength(1);
    expect(renamed()[0][1]).toBe(NEW);
    expect(renamed()[0][0]).not.toBe(NEW);
  });

  it('stays through later saves to the same file', async () => {
    const session = await savedAsNew();
    vi.mocked(ipc.renameProject).mockClear();
    vi.mocked(ipc.setProjectFolders).mockClear();
    session.markProjectDirty();
    await session.saveProjectSession();
    expect(sent()).toEqual([]);
    expect(renamed()).toEqual([]);
  });

  it('follows a switch to .dodstudio', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }), { offerConvert: async () => NEW });
    await session.openProject('D:/p/new.json');
    expect(sent().map(([key]) => key)).toEqual(['D:/p/new.json', NEW]);
    expect(renamed()).toEqual([['D:/p/new.json', NEW]]);
  });

  it('is the copy\'s after Save a copy, and the original keeps what was queued from it', async () => {
    const session = openSession(projectText({ schema: 3, settings: own }));
    await session.openProject(PATH);
    session.markProjectDirty();
    // The original can't be written (its drive is gone), so a copy is offered.
    vi.mocked(ipc.writeProjectFile).mockRejectedValueOnce(new Error('drive gone'));
    vi.mocked(pickSaveFile).mockResolvedValueOnce('D:/p/movie copy.dodstudio');
    expect(await session.saveProjectSession()).toBe(true);
    expect(session.currentPath()).toBe('D:/p/movie copy.dodstudio');
    expect(sent().at(-1)).toEqual(['D:/p/movie copy.dodstudio', ['E:/own'], ['F:/clips']]);
    expect(renamed()).toEqual([]);
  });
});

describe('the log of a Configuration edit that reached the project', () => {
  it('is one line once the typing settles, naming each setting once', async () => {
    const session = openSession(projectText({ schema: 3, settings: { picture: { width: 640 } } }));
    await session.openProject(PATH);
    vi.mocked(ipc.logFrontendEvent).mockClear();
    vi.useFakeTimers();
    try {
      for (const width of [1, 19, 192]) settings.noteFormSaved(appForm({ resolution_width: width }));
      settings.noteFormSaved(appForm({ resolution_width: 192, capture_fps: 300 }));
      expect(ipc.logFrontendEvent).not.toHaveBeenCalled();
      vi.runAllTimers();
      expect(vi.mocked(ipc.logFrontendEvent).mock.calls).toEqual([
        ['[project] Configuration change copied into the open project: resolution_width, capture_fps'],
      ]);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('setOpenProjectSetting (Use N fps on the OBS test)', () => {
  it('changes the project though the form already shows the value', async () => {
    form = appForm({ obs_capture_fps: 60 });
    const session = openSession(projectText({ schema: 3, settings: { picture: { obsCaptureFps: 120 } } }));
    await session.openProject(PATH);
    settings.noteFormSaved(form);
    expect(settings.effectiveSetting('obs_capture_fps', 60)).toBe(120);
    settings.setOpenProjectSetting('obs_capture_fps', 60);
    expect(settings.effectiveSetting('obs_capture_fps', 60)).toBe(60);
    expect(session.needsSavePrompt()).toBe(true);
  });

  it('does nothing with no project open', () => {
    settings.createProjectSettings({ markDirty: () => {} }).clear();
    settings.setOpenProjectSetting('obs_capture_fps', 60);
    expect(settings.effectiveSetting('obs_capture_fps', 240)).toBe(240);
  });
});

describe('loadPcId', () => {
  it('keeps a saved id', () => {
    expect(settings.loadPcId('abc')).toBe(false);
    expect(settings.getPcId()).toBe('abc');
  });

  it('makes one for a file without, and says the file needs saving', () => {
    expect(settings.loadPcId(undefined)).toBe(true);
    expect(settings.getPcId()).not.toBe('');
  });
});
