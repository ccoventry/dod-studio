import { describe, it, expect, vi } from 'vitest';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ pickPathStates: vi.fn(), pickUserFolders: vi.fn() }));

import {
  chooseStartPath, createPickPath, defaultCandidates, folderToRemember, parentOf, PICK_FIELDS, STEAM_COMMON,
} from './pick_path.js';

const file = (path) => ({ path, is_file: true, exact: true, is_root: false });
const dir = (path) => ({ path, is_file: false, exact: true, is_root: false });
const nearest = (path, is_root = false) => ({ path, is_file: false, exact: false, is_root });

// A fake disk: `files` and `dirs` exist; anything else resolves to its
// nearest existing folder, as pick_path_states does.
function disk({ files = [], dirs = [] }) {
  const state = (p) => {
    if (!p) return null;
    if (files.includes(p)) return file(p);
    if (dirs.includes(p)) return dir(p);
    for (let up = parentOf(p); up; up = parentOf(up) === up ? '' : parentOf(up)) {
      if (dirs.includes(up)) return nearest(up, /^[A-Z]:\\$/.test(up));
    }
    return null;
  };
  return vi.fn(async (paths) => paths.map(state));
}

function harness({ files, dirs, picked = null, context = {}, user = { documents: 'C:\\Users\\me\\Documents', videos: 'C:\\Users\\me\\Videos', program_files: 'C:\\Program Files' } } = {}) {
  const open = vi.fn(async () => picked);
  const persist = vi.fn(async () => {});
  const p = createPickPath({
    open,
    pathStates: disk({ files, dirs }),
    userFolders: async () => user,
    getContext: () => context,
    persist,
  });
  return { p, open, persist };
}

describe('parentOf', () => {
  it('keeps a drive root its backslash', () => {
    expect(parentOf('C:\\Games\\hl.exe')).toBe('C:\\Games');
    expect(parentOf('C:\\Games')).toBe('C:\\');
    expect(parentOf('C:\\Games\\')).toBe('C:\\');
    expect(parentOf('D:/demos/a.dem')).toBe('D:/demos');
  });
});

describe('chooseStartPath', () => {
  it('a file field starts on its file, a folder field in its folder', () => {
    expect(chooseStartPath({ states: [file('C:\\HL\\hl.exe'), dir('C:\\Other')] })).toBe('C:\\HL\\hl.exe');
    expect(chooseStartPath({ directory: true, states: [dir('D:\\Demos'), dir('C:\\Other')] })).toBe('D:\\Demos');
  });

  it('a folder picker given a file starts in its folder', () => {
    expect(chooseStartPath({ directory: true, states: [file('C:\\HL\\hl.exe')] })).toBe('C:\\HL');
  });

  it('no path: the remembered folder, then the default', () => {
    expect(chooseStartPath({ states: [null, dir('C:\\Last'), dir('C:\\Default')] })).toBe('C:\\Last');
    expect(chooseStartPath({ states: [null, null, null, dir('C:\\Default')] })).toBe('C:\\Default');
    expect(chooseStartPath({ states: [null, null] })).toBeUndefined();
  });

  it('a moved path: the remembered folder first, then its nearest folder, never a drive root', () => {
    expect(chooseStartPath({ states: [nearest('C:\\HL'), dir('C:\\Last')] })).toBe('C:\\Last');
    expect(chooseStartPath({ states: [nearest('C:\\HL'), null, dir('C:\\Default')] })).toBe('C:\\HL');
    expect(chooseStartPath({ states: [nearest('C:\\', true), null, dir('C:\\Default')] })).toBe('C:\\Default');
  });
});

describe('folderToRemember', () => {
  it("is a file's folder, a folder's parent, a drive itself", () => {
    expect(folderToRemember('C:\\Demos\\a.dem')).toBe('C:\\Demos');
    expect(folderToRemember(['C:\\Demos\\a.dem', 'C:\\Demos\\b.dem'])).toBe('C:\\Demos');
    expect(folderToRemember('D:\\Demos\\Scrims')).toBe('D:\\Demos');
    expect(folderToRemember('G:\\')).toBe('G:\\');
    expect(folderToRemember(null)).toBeNull();
  });
});

describe('defaultCandidates', () => {
  const ctx = { hlPath: 'C:\\Steam\\steamapps\\common\\Half-Life\\hl.exe', gameFolder: 'dod' };
  it('game paths come from hl.exe', () => {
    expect(defaultCandidates('steam', ctx)[0]).toBe('C:\\Steam\\steamapps\\common');
    expect(defaultCandidates('demos', ctx)[0]).toBe('C:\\Steam\\steamapps\\common\\Half-Life\\dod');
    expect(defaultCandidates('steam', {})).toEqual([STEAM_COMMON]);
    expect(defaultCandidates('demos', {})).toEqual([]);
  });
  it('every field has a known default kind', () => {
    const kinds = new Set(['steam', 'game', 'demos', 'videos', 'documents', 'programs', null]);
    Object.values(PICK_FIELDS).forEach((k) => expect(kinds.has(k)).toBe(true));
  });
});

describe('createPickPath', () => {
  it('opens on the current file, with the other options as they were', async () => {
    const { p, open } = harness({ files: ['C:\\HL\\hl.exe'], dirs: ['C:\\HL'] });
    await p.pick({ field: 'config.hl', current: 'C:\\HL\\hl.exe', multiple: false, filters: [{ name: 'Exe', extensions: ['exe'] }] });
    expect(open).toHaveBeenCalledWith({ multiple: false, filters: [{ name: 'Exe', extensions: ['exe'] }], defaultPath: 'C:\\HL\\hl.exe' });
  });

  it('opens a folder field in its folder', async () => {
    const { p, open } = harness({ dirs: ['D:\\Demos'] });
    await p.pick({ field: 'auditor.target_folder', current: 'D:\\Demos', directory: true });
    expect(open.mock.calls[0][0].defaultPath).toBe('D:\\Demos');
  });

  it('a missing value starts in the folder this field last picked from', async () => {
    const { p, open } = harness({ dirs: ['D:\\Clips', 'C:\\Users\\me\\Videos'] });
    p.setFolders({ 'render.find_moved_videos': 'D:\\Clips', 'queue.add_files': 'E:\\Elsewhere' });
    await p.pick({ field: 'render.find_moved_videos', current: '', directory: true });
    expect(open.mock.calls[0][0].defaultPath).toBe('D:\\Clips');
  });

  it('nothing at all: the field default', async () => {
    const hl = 'C:\\Steam\\steamapps\\common\\Half-Life\\hl.exe';
    const { p, open } = harness({
      dirs: ['C:\\Steam\\steamapps\\common', 'C:\\Steam\\steamapps\\common\\Half-Life\\dod', 'C:\\Users\\me\\Videos'],
      context: { hlPath: hl, gameFolder: 'dod' },
    });
    await p.pick({ field: 'queue.add_folder', directory: true });
    await p.pick({ field: 'capture.output_folder', directory: true });
    await p.pick({ field: 'config.hl', current: '' });
    expect(open.mock.calls.map(([o]) => o.defaultPath)).toEqual([
      'C:\\Steam\\steamapps\\common\\Half-Life\\dod',
      'C:\\Users\\me\\Videos',
      'C:\\Steam\\steamapps\\common',
    ]);
  });

  it('no default that exists: no defaultPath, so Windows chooses', async () => {
    const { p, open } = harness({ dirs: [] });
    await p.pick({ field: 'hd.python', title: 'Python' });
    expect(open).toHaveBeenCalledWith({ title: 'Python' });
  });

  it('a fallback the call site gives goes ahead of the field default', async () => {
    const { p, open } = harness({ dirs: ['C:\\Users\\me\\Documents', 'C:\\Users\\me\\Documents\\dod-studio\\projects'] });
    await p.pick({ field: 'project.open', fallback: 'C:\\Users\\me\\Documents\\dod-studio\\projects' });
    expect(open.mock.calls[0][0].defaultPath).toBe('C:\\Users\\me\\Documents\\dod-studio\\projects');
  });

  it('a fallback given as a function is asked for inside the wait', async () => {
    const open = vi.fn(async () => null);
    const order = [];
    const setBusy = (on) => order.push(`busy:${on}`);
    const p2 = createPickPath({ open, pathStates: async () => [null, null, { path: 'C:\\P', exact: true, is_file: false, is_root: false }], userFolders: async () => ({}), setBusy });
    const fallback = vi.fn(async () => { order.push('fallback'); return 'C:\\P'; });
    await p2.pick({ field: 'project.open', fallback });
    expect(order).toEqual(['busy:true', 'fallback', 'busy:false']);
    expect(open.mock.calls[0][0].defaultPath).toBe('C:\\P');
    expect(open.mock.calls[0][0]).not.toHaveProperty('fallback');
  });

  it('a fallback function that fails still opens the dialog', async () => {
    const { p, open } = harness({ dirs: ['C:\\Users\\me\\Documents'] });
    await p.pick({ field: 'project.open', fallback: async () => { throw new Error('no Documents'); } });
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('a successful pick updates the remembered folder and saves it', async () => {
    const { p, persist } = harness({ dirs: [], picked: 'F:\\Downloads\\ffmpeg\\bin\\ffmpeg.exe' });
    p.setFolders({ 'config.hlae': 'C:\\HLAE' });
    await expect(p.pick({ field: 'config.ffmpeg' })).resolves.toBe('F:\\Downloads\\ffmpeg\\bin\\ffmpeg.exe');
    expect(p.getFolders()).toEqual({ 'config.hlae': 'C:\\HLAE', 'config.ffmpeg': 'F:\\Downloads\\ffmpeg\\bin' });
    expect(persist).toHaveBeenCalledTimes(1);
  });

  it('a cancelled pick or the same folder again saves nothing', async () => {
    const { p, persist, open } = harness({ dirs: [] });
    await p.pick({ field: 'config.ffmpeg' });
    p.setFolders({ 'queue.add_files': 'D:\\Demos' });
    open.mockResolvedValueOnce(['D:\\Demos\\a.dem']);
    await p.pick({ field: 'queue.add_files', multiple: true });
    expect(persist).not.toHaveBeenCalled();
  });

  it('a backend that fails still opens the dialog', async () => {
    const open = vi.fn(async () => null);
    const p = createPickPath({ open, pathStates: async () => { throw new Error('gone'); }, userFolders: async () => null });
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    await p.pick({ field: 'config.hl', current: 'C:\\HL\\hl.exe', title: 'hl' });
    expect(open).toHaveBeenCalledWith({ title: 'hl' });
    err.mockRestore();
  });

  it('a second pick while the first is pending opens nothing and resolves null', async () => {
    let finish;
    const open = vi.fn(() => new Promise((resolve) => { finish = resolve; }));
    const setBusy = vi.fn();
    const p = createPickPath({ open, pathStates: async () => [], userFolders: async () => ({}), setBusy });
    const first = p.pick({ field: 'project.open' });
    // A repeat Ctrl+O before the first dialog has even opened, and while it's open.
    await expect(p.pick({ field: 'project.open' })).resolves.toBeNull();
    await vi.waitFor(() => expect(open).toHaveBeenCalledTimes(1));
    await expect(p.pick({ field: 'config.hl' })).resolves.toBeNull();
    expect(open).toHaveBeenCalledTimes(1);
    expect(p.isPicking()).toBe(true);
    expect(setBusy).toHaveBeenLastCalledWith(true);
    finish('C:\\Users\\me\\Documents\\a.json');
    await expect(first).resolves.toBe('C:\\Users\\me\\Documents\\a.json');
    expect(p.isPicking()).toBe(false);
    expect(setBusy).toHaveBeenLastCalledWith(false);
  });

  it('after the first pick returns, the next one opens', async () => {
    const { p, open } = harness({ dirs: [] });
    await p.pick({ field: 'config.hl' });
    await p.pick({ field: 'config.hl' });
    expect(open).toHaveBeenCalledTimes(2);
  });

  it('a dialog that fails lets the next pick open', async () => {
    const open = vi.fn().mockRejectedValueOnce(new Error('dialog failed')).mockResolvedValueOnce('D:\\a.dem');
    const setBusy = vi.fn();
    const p = createPickPath({ open, pathStates: async () => [], userFolders: async () => ({}), setBusy });
    await expect(p.pick({ field: 'analyzer.demo' })).rejects.toThrow('dialog failed');
    expect(setBusy).toHaveBeenLastCalledWith(false);
    await expect(p.pick({ field: 'analyzer.demo' })).resolves.toBe('D:\\a.dem');
    expect(open).toHaveBeenCalledTimes(2);
  });

  it('setFolders keeps only folder strings', () => {
    const { p } = harness();
    p.setFolders({ a: 'C:\\A', b: 3, c: '' });
    expect(p.getFolders()).toEqual({ a: 'C:\\A' });
    p.setFolders(null);
    expect(p.getFolders()).toEqual({});
  });
});

describe('pickSave (#1986)', () => {
  const quiet = () => ({ pathStates: async () => [], userFolders: async () => ({}) });

  it('a second Save dialog while the first is open opens nothing and resolves null', async () => {
    let finish;
    const save = vi.fn(() => new Promise((resolve) => { finish = resolve; }));
    const setBusy = vi.fn();
    const p = createPickPath({ ...quiet(), save, setBusy });
    const first = p.pickSave({ defaultPath: 'movie.dodstudio' });
    await expect(p.pickSave({ defaultPath: 'movie.dodstudio' })).resolves.toBeNull();
    expect(save).toHaveBeenCalledTimes(1);
    expect(setBusy).toHaveBeenLastCalledWith(true);
    finish('D:\\projects\\movie.dodstudio');
    await expect(first).resolves.toBe('D:\\projects\\movie.dodstudio');
    expect(p.isPicking()).toBe(false);
    expect(setBusy).toHaveBeenLastCalledWith(false);
  });

  it('a Save dialog asked for while a Browse dialog is open opens nothing', async () => {
    let finish;
    const open = vi.fn(() => new Promise((resolve) => { finish = resolve; }));
    const save = vi.fn(async () => 'D:\\out.csv');
    const p = createPickPath({ ...quiet(), open, save, setBusy: () => {} });
    const browse = p.pick({ field: 'config.hl' });
    await vi.waitFor(() => expect(open).toHaveBeenCalledTimes(1));
    await expect(p.pickSave({ defaultPath: 'out.csv' })).resolves.toBeNull();
    expect(save).not.toHaveBeenCalled();
    finish(null);
    await browse;
  });

  it('a Browse dialog asked for while a Save dialog is open opens nothing', async () => {
    let finish;
    const save = vi.fn(() => new Promise((resolve) => { finish = resolve; }));
    const open = vi.fn(async () => 'C:\\HL\\hl.exe');
    const p = createPickPath({ ...quiet(), open, save, setBusy: () => {} });
    const saving = p.pickSave({ defaultPath: 'out.csv' });
    await expect(p.pick({ field: 'config.hl' })).resolves.toBeNull();
    expect(open).not.toHaveBeenCalled();
    finish(null);
    await saving;
  });

  it('passes the options to the Save dialog as they were', async () => {
    const save = vi.fn(async () => null);
    const p = createPickPath({ ...quiet(), save, setBusy: () => {} });
    const options = { title: 'Save', defaultPath: 'D:\\a.txt', filters: [{ name: 'Text', extensions: ['txt'] }] };
    await p.pickSave(options);
    expect(save).toHaveBeenCalledWith(options);
  });

  it('options given as a function are asked for inside the one-at-a-time wait', async () => {
    let giveOptions;
    const save = vi.fn(async () => 'D:\\projects\\a.dodstudio');
    const p = createPickPath({ ...quiet(), save, setBusy: () => {} });
    const first = p.pickSave(() => new Promise((resolve) => { giveOptions = resolve; }));
    // A second press while the backend is still asked for the default folder.
    await expect(p.pickSave({ defaultPath: 'x' })).resolves.toBeNull();
    giveOptions({ defaultPath: 'D:\\projects' });
    await expect(first).resolves.toBe('D:\\projects\\a.dodstudio');
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({ defaultPath: 'D:\\projects' });
  });

  it('Save options that fail to come let the next Save dialog open', async () => {
    const save = vi.fn(async () => 'D:\\b.csv');
    const setBusy = vi.fn();
    const p = createPickPath({ ...quiet(), save, setBusy });
    await expect(p.pickSave(async () => { throw new Error('no folder'); })).rejects.toThrow('no folder');
    expect(save).not.toHaveBeenCalled();
    expect(p.isPicking()).toBe(false);
    expect(setBusy).toHaveBeenLastCalledWith(false);
    await expect(p.pickSave({})).resolves.toBe('D:\\b.csv');
  });

  it('a Save dialog that fails lets the next one open', async () => {
    const save = vi.fn().mockRejectedValueOnce(new Error('dialog failed')).mockResolvedValueOnce('D:\\b.csv');
    const setBusy = vi.fn();
    const p = createPickPath({ ...quiet(), save, setBusy });
    await expect(p.pickSave({})).rejects.toThrow('dialog failed');
    expect(setBusy).toHaveBeenLastCalledWith(false);
    await expect(p.pickSave({})).resolves.toBe('D:\\b.csv');
  });
});

// Which modules reach the dialog plugin's file dialogs (#1986 review): any
// import of the plugin, at any depth under `dir`, except named imports of its
// message boxes alone. A namespace, default or dynamic import counts, since
// each can call `save` or `open` past pick_path.js's guard.
const MESSAGE_BOXES = new Set(['confirm', 'ask', 'message']);
const PLUGIN = String.raw`['"]@tauri-apps\/plugin-dialog['"]`;
const STATIC_RE = new RegExp(String.raw`(?:import|export)\s*([^;]*?)\s*from\s*${PLUGIN}`, 'g');
const DYNAMIC_RE = new RegExp(String.raw`import\s*\(\s*${PLUGIN}\s*\)`);

function reachesFileDialogs(source) {
  if (DYNAMIC_RE.test(source)) return true;
  return [...source.matchAll(STATIC_RE)].some(([, clause]) => {
    const named = /^\{([^}]*)\}$/.exec(clause.trim());
    if (!named) return true;
    return named[1].split(',').map((n) => n.trim().split(/\s+as\s+/)[0]).filter(Boolean)
      .some((name) => !MESSAGE_BOXES.has(name));
  });
}

function sourceFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    if (entry.isDirectory()) {
      return ['node_modules', 'test_fixtures'].includes(entry.name) ? [] : sourceFiles(new URL(`${entry.name}/`, dir));
    }
    return entry.name.endsWith('.js') && !entry.name.endsWith('.test.js') ? [new URL(entry.name, dir)] : [];
  });
}

function fileDialogImporters(dir) {
  return sourceFiles(dir)
    .filter((url) => reachesFileDialogs(readFileSync(url, 'utf8')))
    .map((url) => url.pathname.slice(dir.pathname.length));
}

describe('the dialog plugin', () => {
  it("only pick_path.js imports its open or save, so every file dialog goes through the one-at-a-time guard (#1986)", () => {
    expect(fileDialogImporters(new URL('.', import.meta.url))).toEqual(['pick_path.js']);
  });

  it('counts every way of importing the plugin but its message boxes by name', () => {
    expect(reachesFileDialogs("import { confirm } from '@tauri-apps/plugin-dialog';")).toBe(false);
    expect(reachesFileDialogs("import { ask as askUser, message } from \"@tauri-apps/plugin-dialog\";")).toBe(false);
    expect(reachesFileDialogs("import { save } from '@tauri-apps/plugin-dialog';")).toBe(true);
    expect(reachesFileDialogs("import { confirm, open as pick } from '@tauri-apps/plugin-dialog';")).toBe(true);
    expect(reachesFileDialogs("import * as dialog from '@tauri-apps/plugin-dialog';")).toBe(true);
    expect(reachesFileDialogs("import dialog, { confirm } from '@tauri-apps/plugin-dialog';")).toBe(true);
    expect(reachesFileDialogs("const { save } = await import('@tauri-apps/plugin-dialog');")).toBe(true);
    expect(reachesFileDialogs("export { save } from '@tauri-apps/plugin-dialog';")).toBe(true);
  });

  it('looks in subfolders, skipping tests and fixtures', () => {
    const root = mkdtempSync(join(tmpdir(), 'dialog-scan-'));
    try {
      mkdirSync(join(root, 'area'));
      mkdirSync(join(root, 'test_fixtures'));
      writeFileSync(join(root, 'area', 'export_csv.js'), "import * as d from '@tauri-apps/plugin-dialog';\n");
      writeFileSync(join(root, 'area', 'export_csv.test.js'), "import { save } from '@tauri-apps/plugin-dialog';\n");
      writeFileSync(join(root, 'test_fixtures', 'f.js'), "import { save } from '@tauri-apps/plugin-dialog';\n");
      expect(fileDialogImporters(pathToFileURL(`${root}/`))).toEqual(['area/export_csv.js']);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
