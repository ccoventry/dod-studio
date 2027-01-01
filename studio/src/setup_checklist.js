// setup_checklist.js
// What DoD Studio needs before it can capture, and how much of it is set
// (#599). Pure: the Setup window (setup_window.js) and the Highlights page's
// checklist card (setup_card.js) both read one answer from here, so they
// never disagree about what is done. No DOM, no IPC.

import { fileNameOf, driveLabel, shownPath } from './path_display.js';
import { BYTES_PER_MB, BYTES_PER_GB, BYTES_PER_TB } from './byte_size.js';

/** The steps in the order the Setup window walks them. */
export const SETUP_STEPS = ['hl', 'hlae', 'ffmpeg', 'captures', 'renders', 'demos'];

/** The steps Start Capture Batch needs; the others are optional. The new look's
 *  question comes before them all. */
const REQUIRED_STEPS = ['use', 'hl', 'hlae', 'captures'];

/** The steps of the answers that leave some out. The game never starts without HLAE,
 *  so every answer needs both. */
const STEPS_WITHOUT_CAPTURES = {
  commands: ['hl', 'hlae'],
  demos: ['hl', 'hlae', 'demos'],
};

/**
 * The steps for what Studio is used for (setup_use.js). 'capture' is someone who was
 * never asked: today's steps, with no question before them.
 */
function stepsFor(use) {
  if (use === 'capture') return SETUP_STEPS;
  return ['use', ...(STEPS_WITHOUT_CAPTURES[use] || SETUP_STEPS)];
}

/**
 * Whether `hlPath` is the hl.exe in Steam's own `steamapps/common/Half-Life`
 * folder -- normally the copy people play online with, which must never have
 * HLAE or our hook DLL loaded into it (docs/vac_safety.md, #373). A warning,
 * not a block: someone may keep only that one install and never play online.
 */
export function isSteamPlayInstall(hlPath) {
  const normalised = (hlPath || '').trim().replace(/\\/g, '/').toLowerCase();
  return normalised.endsWith('/steamapps/common/half-life/hl.exe');
}

/**
 * Whether Studio would launch Steam's own Half-Life with its own `dod`
 * folder, the pair people play online with. A copy of the dod folder beside
 * it (`dod_movies`, picked as the Game Folder) keeps movie files out of that
 * game, so only this pair gets the "highly recommended" note.
 */
export function usesPlayFolder(hlPath, gameFolder) {
  return isSteamPlayInstall(hlPath) && (gameFolder || 'dod').trim().toLowerCase() === 'dod';
}

/** The program each path must name: any other .exe (hlds.exe sits beside
 *  hl.exe in every install) passes the picker's filter but can't run. */
export const EXE_NAMES = { hl: 'hl.exe', hlae: 'HLAE.exe' };

/** The file name of `path` when it is not `expected` (case doesn't matter),
 *  else ''. A blank path is not wrong, only unset. */
export function wrongExeName(path, expected) {
  const name = fileNameOf((path || '').trim());
  return name && name.toLowerCase() !== expected.toLowerCase() ? name : '';
}

/** A path state from diagnose_executable_paths counts as set only when it
 *  names a file, and the right one. An unknown state (no check ran yet)
 *  trusts the text. */
function pathIsSet(path, state, expected) {
  if (!(path || '').trim() || wrongExeName(path, expected)) return false;
  return state == null || state === 'ok';
}

/** A folder list counts once a folder is in it. Free space, when known,
 *  must be above zero on at least one entry: a list of unmounted drives is
 *  not a place captures can go. */
function foldersAreSet(folders) {
  const list = (folders || []).filter((f) => f && (f.path || '').trim());
  if (!list.length) return false;
  const measured = list.filter((f) => typeof f.freeBytes === 'number');
  return !measured.length || measured.some((f) => f.freeBytes > 0);
}

/**
 * Which steps are done.
 *
 * @param {object} state
 *   hlPath, hlaePath: the two executables as typed.
 *   hlState, hlaeState: 'ok' | 'empty' | 'not_found' | 'not_a_file' | undefined.
 *   ffmpegUsable: whether HLAE can run FFmpeg (null while unknown).
 *   appFfmpeg: the ffmpeg.exe DoD Studio itself renders with, '' when it
 *     finds none (undefined while unknown).
 *   targetDrives, renderExportDirs: [{ path, drive, freeBytes }], `drive`
 *     where its files really land (capture_folder_drives).
 *   demoCount: demos in the Master Queue.
 *   pinnedFolders: the remembered demo folders.
 *   use: what Studio is used for, '' while the new look's question is open.
 * @returns {{ steps: Array<{key, required, done}>, doneCount, total,
 *   requiredDone, requiredTotal, allRequiredDone, nextIndex }}
 *   `nextIndex` is the first step not done (the required ones first), or 0.
 */
export function setupChecklist(state = {}) {
  const { use = 'capture' } = state;
  const done = {
    use: use !== '',
    hl: pathIsSet(state.hlPath, state.hlState, EXE_NAMES.hl),
    hlae: pathIsSet(state.hlaePath, state.hlaeState, EXE_NAMES.hlae),
    // Both halves: HLAE for Video capture, DoD Studio for Render and Finish
    // clips. HLAE's own bundled copy leaves Studio without one.
    ffmpeg: state.ffmpegUsable === true && state.appFfmpeg !== '',
    captures: foldersAreSet(state.targetDrives),
    renders: foldersAreSet(state.renderExportDirs),
    demos: (state.demoCount || 0) > 0 || (state.pinnedFolders || []).length > 0,
  };
  const steps = stepsFor(use).map((key) => ({
    key,
    required: REQUIRED_STEPS.includes(key),
    done: done[key],
  }));
  const required = steps.filter((s) => s.required);
  const requiredDone = required.filter((s) => s.done).length;
  const firstRequiredTodo = steps.findIndex((s) => s.required && !s.done);
  const firstTodo = steps.findIndex((s) => !s.done);
  return {
    steps,
    doneCount: steps.filter((s) => s.done).length,
    total: steps.length,
    requiredDone,
    requiredTotal: required.length,
    allRequiredDone: requiredDone === required.length,
    nextIndex: firstRequiredTodo !== -1 ? firstRequiredTodo : (firstTodo !== -1 ? firstTodo : 0),
  };
}

/**
 * Whether the Setup window opens by itself at launch: something required is
 * missing and the user has not skipped setup. A fresh install has every path
 * blank, so this covers the first launch with no flag of its own; a path that
 * goes missing later (a moved install) reopens it, because finishing setup
 * clears the skip (setup_window.js).
 */
export function shouldOpenSetupAtLaunch(checklist, setupDismissed) {
  return !checklist.allRequiredDone && !setupDismissed;
}

/** The index of `key` in `steps` (a checklist's), 0 for one that isn't there. */
export function stepIndex(steps, key) {
  return Math.max(0, steps.findIndex((step) => step.key === key));
}

/** Bytes as "412 GB" or "1.6 TB"; under a gigabyte in MB. */
export function formatBytes(bytes) {
  if (typeof bytes !== 'number' || !(bytes >= 0)) return '';
  const tb = bytes / BYTES_PER_TB;
  if (tb >= 1) return `${tb < 10 ? tb.toFixed(1) : Math.round(tb)} TB`;
  const gb = bytes / BYTES_PER_GB;
  if (gb >= 1) return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`;
  return `${Math.round(bytes / BYTES_PER_MB)} MB`;
}

/**
 * The drive a folder's free space is on, as its "free on" line names it:
 * `drive`, the folder its volume is mounted at past a junction or a `subst`
 * drive (#2056: a folder on G: linked to F: is on F:), as `F:` for a drive's
 * root and as the folder for a disk mounted in one; else the drive in its
 * own path.
 */
export function folderDrive({ path, drive } = {}) {
  if (!drive) return driveLabel(path);
  const mount = shownPath(drive).replace(/[\\/]+$/, '');
  return /^[A-Za-z]:$/.test(mount) ? mount.toUpperCase() : mount;
}

/** `paths` (blanks dropped) as `[{ path, drive }]`: `drive` from
 *  `drivesOf(paths)` (the backend's capture_folder_drives, one per path, in
 *  order), null for each when that call fails, so folderDrive falls back to
 *  the path's own letter. */
export async function folderDrives(paths, drivesOf) {
  const list = (paths || []).filter(Boolean);
  // The drive each one's files land on, past a junction (#2056).
  const drives = await Promise.resolve().then(() => drivesOf(list)).catch(() => []);
  return list.map((path, i) => ({ path, drive: drives?.[i] || null }));
}

/** folderDrives with each folder's free space from `freeOf(path)` as
 *  `freeBytes`, left out when that call fails: the Setup window's folder
 *  lines (setup_wiring.js), which name `drive` (#2056). */
export async function folderSpaces(paths, { drivesOf, freeOf }) {
  const folders = await folderDrives(paths, drivesOf);
  return Promise.all(folders.map(async (folder) => {
    try {
      return { ...folder, freeBytes: await freeOf(folder.path) };
    } catch {
      return folder;
    }
  }));
}

/** The movie install's demo folder: `dod` beside hl.exe. '' with no path. */
export function defaultDemoFolder(hlPath) {
  const p = (hlPath || '').trim();
  const cut = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/'));
  if (cut <= 0) return '';
  const sep = p[cut];
  return `${p.slice(0, cut)}${sep}dod`;
}

/** Folders after the first on a drive, each with the earlier folder on that
 *  drive: `[{ path, drive, first }]`. Folders on one drive share its free
 *  space, so the later one adds no room (Render still scans capture folders
 *  for takes, so it's a warning, not a refusal). Each of `folders` is
 *  `{ path, drive }` as folderDrive reads it (a folder behind a junction is
 *  on its target's drive, #2056) or a bare path, on its own drive letter. */
export function sameDriveFolders(folders) {
  const firstOn = new Map();
  const repeats = [];
  for (const raw of folders || []) {
    const folder = typeof raw === 'string' ? { path: raw } : raw || {};
    const path = (folder.path || '').trim();
    const drive = path && folderDrive({ path, drive: folder.drive });
    if (!drive) continue;
    const key = drive.toLowerCase();
    if (firstOn.has(key)) repeats.push({ path, drive, first: firstOn.get(key) });
    else firstOn.set(key, path);
  }
  return repeats;
}

/** The engine build behind a packet-entity limit (packet_entity_limit.js):
 *  1024 is the 25th Anniversary build, 256 the one before it. */
export function engineBuild(limit) {
  if (limit === 1024) return 'anniversary';
  if (limit === 256) return 'pre_anniversary';
  return null;
}
