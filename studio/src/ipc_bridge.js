import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getVersion } from '@tauri-apps/api/app';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { numberField } from './number_field.js';
import { previewErrorText } from './preview_error.js';
import { repairError } from './repair_error.js';

/** Writes one line to today's activity log — for frontend-only events (the
 *  Master Queue's Clear Untracked/Selected/All and row-delete actions) that
 *  have no other IPC call to log from. Best-effort: logs to the console on
 *  failure rather than toasting, since a lost log line isn't worth
 *  interrupting the user over (every toast is logged here, #873).
 *  One line at a time: the command runs off the window's thread, where two
 *  lines sent at once could land in either order. */
let logQueue = Promise.resolve();
export function logFrontendEvent(message) {
  logQueue = logQueue.then(() => invoke('log_frontend_event', { message })).catch((err) => {
    console.error("IPC Execution Error (log_frontend_event):", err);
  });
}

/** Resolves once every line logFrontendEvent queued before the call has been
 *  sent, or after `capMs` if one never gets its answer. close_guard.js waits
 *  for it before destroying the window, which would otherwise drop the
 *  close's last lines still in the queue (#2012); the cap keeps a stuck
 *  write from holding the close. Never rejects (the queue catches its own). */
export function drainFrontendLog(capMs = 1000) {
  let timer;
  const cap = new Promise((resolve) => { timer = setTimeout(resolve, capMs); });
  return Promise.race([logQueue, cap]).finally(() => clearTimeout(timer));
}

/** Opens Explorer with today's activity log pre-selected — AppData/logs
 *  isn't somewhere most users would think to go looking on their own. */
export async function openActivityLog() {
  return invoke('get_activity_log_path')
    .then((path) => revealItemInDir(path))
    .catch((err) => {
      console.error("IPC Execution Error (get_activity_log_path):", err);
      showToast(STRINGS.IPC.logFileOpenFailed(err), 'error');
    });
}

/** `Documents\dod-studio\projects` (made if missing), where Save and Load
 *  Project start (#354), or null when it can't be had: the dialogs then open
 *  wherever they would anyway, so this is logged, not toasted. */
export async function defaultProjectsDir() {
  return invoke("default_projects_dir")
    .catch((err) => {
      console.error("IPC Execution Error (default_projects_dir):", err);
      return null;
    });
}

/** One boolean per path: whether it is a file that's there (#935, Open
 *  Recent's missing entries). `null` when the check itself failed. */
export async function filesExist(paths) {
  return invoke("files_exist", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (files_exist):", err);
      return null;
    });
}

/** Files Windows asked Studio to open and not yet opened (#528,
 *  launch_files.js), oldest first; each is handed out once. */
export async function takeOpenFiles() {
  return invoke("take_open_files")
    .catch((err) => {
      console.error("IPC Execution Error (take_open_files):", err);
      return [];
    });
}

/** Whether this window opened beside another Studio window that did not take
 *  its files (#2080, opened_beside.js); true at most once. */
export async function takeOpenedBeside() {
  return invoke("take_opened_beside")
    .catch((err) => {
      console.error("IPC Execution Error (take_opened_beside):", err);
      return false;
    });
}

/** Tells the backend Studio is closing, so a file opened from Explorer from
 *  now on opens in a new window rather than in this one, which is about to
 *  go (#2080). Best-effort: a failure only leaves that short gap, so it is
 *  logged to the console and the close goes on. */
export async function stopTakingOpenFiles() {
  return invoke("stop_taking_open_files")
    .catch((err) => {
      console.error("IPC Execution Error (stop_taking_open_files):", err);
    });
}

/** Undoes stopTakingOpenFiles() when a close leaves Studio open after all, so
 *  files opened from Explorer open in this window again (#2080, #2012). */
export async function takeOpenFilesAgain() {
  return invoke("take_open_files_again")
    .catch((err) => {
      console.error("IPC Execution Error (take_open_files_again):", err);
    });
}

/** The `.dodstudio` name a just-loaded `.json` project could switch to
 *  (#528, project_convert.js), or null when there's nothing to offer or the
 *  check failed. */
export async function projectConvertOffer(path) {
  return invoke("project_convert_offer", { path })
    .catch((err) => {
      console.error("IPC Execution Error (project_convert_offer):", err);
      return null;
    });
}

/** Renames a `.json` project to `.dodstudio`; resolves the new path, rejects
 *  with the backend's message (say, the name is taken). */
export async function convertProjectFile(path) {
  return invoke("convert_project_file", { path })
    .catch((err) => {
      console.error("IPC Execution Error (convert_project_file):", err);
      throw err;
    });
}

/** A project file's text, for Rescan Recent Sessions' count and backup
 *  (#938) and a batch catch-up's change to a closed project (#545). Rejects with the backend's message, which names the file. */
export async function readProjectFile(path) {
  return invoke("load_project_session", { path })
    .catch((err) => {
      console.error("IPC Execution Error (load_project_session):", err);
      throw err;
    });
}

/** Whether DoD Studio is in `.dem`'s Open With list (#528):
 *  `{ registered, thisCopy, otherExe }`, or null when it couldn't be read. */
export async function demOpenWithStatus() {
  return invoke("dem_open_with_status")
    .catch((err) => {
      console.error("IPC Execution Error (dem_open_with_status):", err);
      return null;
    });
}

/** Adds DoD Studio to `.dem`'s Open With list, or removes it. Resolves the
 *  new status; rejects with the backend's message when the registry write
 *  failed, so the setting can say so. */
export async function setDemOpenWith(enabled) {
  return invoke("set_dem_open_with", { enabled })
    .catch((err) => {
      console.error("IPC Execution Error (set_dem_open_with):", err);
      throw err;
    });
}

/** Writes `contents` to `path` (a project backup, #938). Rejects with the
 *  backend's message, which names the file. */
export async function writeProjectFile(path, contents) {
  return invoke("save_project_session", { path, contents })
    .catch((err) => {
      console.error("IPC Execution Error (save_project_session):", err);
      throw err;
    });
}

/**
 * Resolves `{ demos, unchanged }`. `known` is demo_identity.js's knownDemo for demos
 * already in the queue: the backend skips each one whose file is unchanged on
 * disk and counts it in `unchanged` instead of parsing it again.
 * `includeSubfolders` false reads only each folder's own demos (#531);
 * `gamePath`, the game's exe, finds the maps the wallshot tag needs (#621).
 */
/**
 * Files and folders dropped from Windows (#530), sorted on disk: resolves
 * `{ demos, folders, skipped }` (skipped: file names).
 */
export async function sortDroppedPaths(paths) {
  return invoke("sort_dropped_paths", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (sort_dropped_paths):", err);
      showToast(STRINGS.IPC.dropError(err), 'error');
      throw err;
    });
}

export async function scanDirectory(scanId, scanPaths, known = [], workers = undefined, { includeSubfolders = true, gamePath = undefined } = {}) {
  return invoke("scan_directory", { scanId, paths: scanPaths, known, workers, includeSubfolders, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (scan_directory):", err);
      showToast(STRINGS.IPC.scanError(err), 'error');
      throw err;
    });
}

/** For each of `demos` (outside_copies.js's), in order, the other files of its recording
 *  that Studio knows of (#1584); null when that couldn't be asked. No toast: only a hint
 *  goes missing. */
export async function otherDemoCopies(demos, opened) {
  return invoke("other_demo_copies", { demos, opened })
    .catch((err) => {
      console.error("IPC Execution Error (other_demo_copies):", err);
      return null;
    });
}

/** The demos of the match of the demo at `path` that Studio knows of (#1584): its HLTV
 *  demos, or for an HLTV demo the POV ones; `loads`: the map loads it goes through. Each `{ path, files }`, `files` all of that
 *  recording and `path` null for one not to be offered; null when that couldn't be asked. No toast: only a hint goes missing. */
export async function matchDemosOf(path, isHltv, loads) {
  return invoke("match_demos_of", { path, isHltv, loads })
    .catch((err) => {
      console.error("IPC Execution Error (match_demos_of):", err);
      return null;
    });
}

// What a rescan of `paths` has to do (#937): `{ cached, upgradable, to_parse,
// bytes_to_parse }`, from the analyzer cache's file names and first bytes.
// No toast on failure: the rescan prompt just leaves its time line out.
export async function estimateRescan(paths) {
  return invoke("estimate_rescan", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (estimate_rescan):", err);
      throw err;
    });
}

// Paths of the demos (knownDemo's) whose file no longer matches its saved key
// (#21) or end (#1972).
// Empty when the check itself fails, so a broken check never blocks a batch.
// `onProgress({ done, total })` gets `changed_demos_progress` while it reads
// them (#953).
export async function changedDemos(demos, onProgress = null) {
  const unlisten = onProgress
    ? await listen('changed_demos_progress', (event) => onProgress(event.payload)).catch(() => null)
    : null;
  try {
    return await invoke("changed_demos", { demos })
      .catch((err) => {
        console.error("IPC Execution Error (changed_demos):", err);
        return [];
      });
  } finally {
    unlisten?.();
  }
}

// The same check for a caller that takes demos out of the queue on the answer
// (#1963), so it errs the other way: a file that can't be read counts as
// changed, and it resolves null when the check itself fails.
export async function demosNotAsScanned(demos) {
  return invoke("changed_demos", { demos, unreadableToo: true })
    .catch((err) => {
      console.error("IPC Execution Error (changed_demos, unreadable too):", err);
      return null;
    });
}

// Tells one missing-demo search's events from another's: two can run at once
// (a project opened during a look).
let lastSearchId = 0;

/** Which of `demos` (knownDemo's) are missing, each with the file in
 *  `searchDirs` that is the same demo, if one is. `taken` are the files the
 *  queue's rows use, never offered; `moved` (`{ from, to }`) is a demo just
 *  located, whose neighbours are looked for at the same place first (#1964).
 *  `onSearch(missing)` is told once that some are missing and are searched
 *  for, `onSamePlace({ done, total })` how far the look at the same place is.
 *  `null` when the check itself failed, which is not "none are missing". */
export async function locateMissingDemos(demos, searchDirs, {
  taken = [], moved = null, onSearch = null, onSamePlace = null,
} = {}) {
  lastSearchId += 1;
  const searchId = lastSearchId;
  const follow = (event, tell) => tell && listen(event, ({ payload }) => {
    if (payload.id === searchId) tell(payload);
  }).catch((err) => {
    // The search runs all the same, without its progress.
    console.error(`Failed to listen to ${event}:`, err);
    return null;
  });
  const unlisten = await Promise.all([
    follow('missing_demos_search', onSearch && (({ missing }) => onSearch(missing))),
    follow('missing_demos_same_place', onSamePlace && (({ done, total }) => onSamePlace({ done, total }))),
  ]);
  try {
    return await invoke("locate_missing_demos", { demos, searchDirs, taken, moved, searchId })
      .catch((err) => {
        console.error("IPC Execution Error (locate_missing_demos):", err);
        return null;
      });
  } finally {
    unlisten.forEach((stop) => stop?.());
  }
}

/** Whether each file is the demo with the key and end beside it (knownDemo's,
 *  `path` the file): `'same'`, `'different'`, `'different_end'` (its size and
 *  start, another end) or `'unreadable'`. `null` when the check failed. */
export async function matchDemoFiles(files) {
  return invoke("match_demo_files", { files })
    .catch((err) => {
      console.error("IPC Execution Error (match_demo_files):", err);
      return null;
    });
}

/** Moves the analyzer cache entries of demos the queue now reads from
 *  another file of the same recording, `[{ from, to, file_key, file_tail, cut_off }]` (#1973).
 *  Resolves how many have an entry at their new path, or `null` when it
 *  failed, which the activity log says with its error: the demos are then
 *  read again when next grouped or scanned. */
export async function followRelocatedDemos(demos) {
  return invoke("follow_relocated_demos", { demos })
    .catch((err) => {
      console.error("IPC Execution Error (follow_relocated_demos):", err);
      logFrontendEvent(STRINGS.MISSING_DEMOS.followFailedLog(err));
      return null;
    });
}

// Total RAM for the scan worker hint (#246). Quiet on failure: the hint just
// leaves out the "this PC has" half.
export async function systemMemoryBytes() {
  return invoke("system_memory_bytes")
    .catch((err) => {
      console.error("IPC Execution Error (system_memory_bytes):", err);
      return null;
    });
}

// The built-in command profiles (#911). On failure the Commands tab lists
// only the user's own profiles.
export async function builtinCommandProfiles() {
  return invoke("builtin_command_profiles")
    .catch((err) => {
      console.error("IPC Execution Error (builtin_command_profiles):", err);
      return [];
    });
}

// Map library checks. Deliberately quiet on failure: a demo whose map cannot be
// checked is still a demo the user can work with, so this reports and returns
// nothing rather than interrupting a scan that otherwise succeeded.
export async function checkDemoMaps(demoPaths, gamePath) {
  return invoke("check_demo_maps", { demoPaths, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (check_demo_maps):", err);
      return [];
    });
}

/** Downloads one map; `job` (download_progress.js `downloadJobId`) is what
 *  `cancelMapDownload` stops it by (#1616). */
export async function downloadMap(mapName, expectedChecksum, gamePath, job) {
  return invoke("download_map", { mapName, expectedChecksum, gamePath, job })
    .catch((err) => {
      console.error("IPC Execution Error (download_map):", err);
      throw err;
    });
}

/** Stops the map download `job` at once (#1616). */
export async function cancelMapDownload(job) {
  return invoke("cancel_map_download", { job })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_map_download):", err);
    });
}

/** The demos of `demoPaths` whose map names a WAD file the game opens and
 *  can't find, so loading it stops the game (#1592): [{ demoPath, demoName,
 *  mapName, wads }]. Rejects with the reason. */
export async function demoMissingWads(demoPaths, gamePath) {
  return invoke("demo_missing_wads", { demoPaths, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (demo_missing_wads):", err);
      throw err;
    });
}

/** Puts each of `wads` into the game folder's _addon, from the map mirror or
 *  another Half-Life install on this PC (#1592): [{ name, source, from,
 *  installedPath, error, cancelled }], one per WAD. Sends
 *  `wad_download_progress`. `job` (download_progress.js `downloadJobId`) is
 *  what `cancelWadDownload` stops it by (#1616). */
export async function fetchMissingWads(wads, gamePath, job) {
  return invoke("fetch_missing_wads", { wads, gamePath, job })
    .catch((err) => {
      console.error("IPC Execution Error (fetch_missing_wads):", err);
      throw err;
    });
}

/** Stops the Get WADs `job`: the WAD in hand at once, the rest left out
 *  with `cancelled: true` (#1616). */
export async function cancelWadDownload(job) {
  return invoke("cancel_wad_download", { job })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_wad_download):", err);
    });
}

/** For a batch in the game that is open already: one line per map whose
 *  demos of `demoPaths` that game won't play on their version (#1547). */
export async function openGameMapWarnings(demoPaths, gamePath) {
  return invoke("open_game_map_warnings", { demoPaths, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (open_game_map_warnings):", err);
      throw err;
    });
}

/** The demos of `demoPaths` a batch wouldn't play on the version of their map
 *  they were recorded on: [{ demoPath, demoName, mapName }] (#1547). */
export async function planMapBuilds(demoPaths, gamePath) {
  return invoke("plan_map_builds", { demoPaths, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (plan_map_builds):", err);
      throw err;
    });
}

/** Adds `sourcePath` to the map builds of the install `gamePath` points at, as
 *  a build of `mapName` (#1547). Resolves with { mapName, checksum, path,
 *  alreadyThere }; rejects with the reason. */
export async function addMapBuild(mapName, sourcePath, gamePath) {
  return invoke("add_map_build", { mapName, sourcePath, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (add_map_build):", err);
      throw err;
    });
}

// What the pre-roll and post-roll have to cover. Quiet on failure: a timing
// hint that cannot be computed is not worth interrupting anyone over.
export async function getRollFloors(preRoll, postRoll, decalFlush, customCommands = []) {
  const recordStartLead = numberField('#config-record-start-lead', 5.0);
  const recordStopTrail = numberField('#config-record-stop-trail', 5.0);
  return invoke("roll_floors", { preRoll, postRoll, recordStartLead, recordStopTrail, decalFlush, customCommands })
    .catch((err) => {
      console.error("IPC Execution Error (roll_floors):", err);
      return null;
    });
}

export async function scanGameConfigs(
  gamePath,
  initCommands = [],
  customCommands = [],
  context = {}
) {
  return invoke("scan_game_configs", {
    gamePath,
    initCommands,
    customCommands,
    captureFps: context.captureFps ?? null,
    decalFlush: context.decalFlush ?? null,
  })
    .catch((err) => {
      console.error("IPC Execution Error (scan_game_configs):", err);
      return { unseen: [], conflicts: [], asymmetric: [], custom: [], bannedInit: [], bannedScheduled: [], tooLongInit: [], tooLongScheduled: [], decalDefaultRing: null, decalFlushIsNoop: false, noopInit: [], filteredInit: [], filteredScheduled: [], filterApplies: false, missingExec: [], configCfgWritable: false, separateHud: false };
    });
}

/**
 * Every setting, its value and where it came from (#478): live from the
 * game when one Studio started is open, else from the config files. Takes
 * the same request as `scanGameConfigs`. Rejects with the error text.
 */
export async function settingValues(gamePath, initCommands = [], customCommands = [], context = {}) {
  return invoke('setting_values', {
    gamePath,
    initCommands,
    customCommands,
    captureFps: context.captureFps ?? null,
    decalFlush: context.decalFlush ?? null,
  }).catch((err) => {
    console.error('IPC Execution Error (setting_values):', err);
    throw err;
  });
}

/** Rejects with what is wrong; the caller says it. */
export async function validatePaths(hlaePath, hlPath) {
  return await invoke('validate_paths', { hlaePath, hlPath })
    .catch((err) => {
      console.error("IPC Execution Error (validate_paths):", err);
      throw err;
    });
}

/**
 * Whether HLAE can reach an FFmpeg of its own.
 *
 * A different question from Render Studio's FFmpeg: `mirv_movie_ffmpeg` makes
 * HLAE spawn one itself and it does not consult the app's resolution chain, so
 * a missing one is only discovered as a capture that finishes and produces no
 * video. See `docs/direct_to_video_capture.md`.
 */
/**
 * Whether each configured executable path points at a file. Returns a state per
 * path ("ok" | "empty" | "not_found" | "not_a_file"), not a message — the
 * wording lives in strings.js with everything else the user reads.
 */
export async function diagnoseExecutablePaths(paths) {
  return await invoke('diagnose_executable_paths', { paths })
    .catch((err) => {
      console.error("IPC Execution Error (diagnose_executable_paths):", err);
      throw err;
    });
}

/** The folders beside `gamePath`'s hl.exe holding a liblist.gam and a cl_dlls/client.dll (#402, #768). */
export async function listGameFolders(gamePath) {
  return await invoke('list_game_folders', { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (list_game_folders):", err);
      throw err;
    });
}

/** Setup's movie copy (#939): the sizes of the `dod` beside hl.exe (`files`,
 *  `bytes` without demos, `demo_files`, `demo_bytes`), the drive's
 *  `free_bytes` (null when unknown), `headroom_bytes`, the names `existing`
 *  in the Half-Life folder and the `default_name`. */
export async function movieCopyPlan(gamePath) {
  return invoke('movie_copy_plan', { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (movie_copy_plan):", err);
      throw err;
    });
}

/** Copies `dod` to `name`; resolves `{ state: 'done', folder, target, files,
 *  bytes }` or `{ state: 'cancelled' }`. Progress comes as
 *  `movie_copy_progress` events. */
export async function startMovieCopy(gamePath, name, includeDemos) {
  return invoke('start_movie_copy', { gamePath, name, includeDemos })
    .catch((err) => {
      console.error("IPC Execution Error (start_movie_copy):", err);
      throw err;
    });
}

export async function cancelMovieCopy() {
  return invoke('cancel_movie_copy')
    .catch((err) => {
      console.error("IPC Execution Error (cancel_movie_copy):", err);
      throw err;
    });
}

/** Which of `paths` are on Google Drive, `[{ path, bytes }]` (#1993), or null
 *  when that couldn't be told. Reads no demo. */
export async function demosOnGoogleDrive(paths) {
  return invoke('demos_on_google_drive', { paths })
    .catch((err) => {
      console.error("IPC Execution Error (demos_on_google_drive):", err);
      logFrontendEvent(STRINGS.LOCAL_COPIES.lookFailedLog(err));
      return null;
    });
}

/** Whether `folder` can take copies of `paths` (`taken`: the rows' files):
 *  `{ exists, on_google_drive, free_bytes (null when unknown), needed_bytes,
 *  headroom_bytes }`, or null when that couldn't be told. */
export async function localCopyRoom(folder, paths, taken) {
  return invoke('local_copy_room', { folder, paths, taken })
    .catch((err) => {
      console.error("IPC Execution Error (local_copy_room):", err);
      return null;
    });
}

/** Copies `demos` (`[{ path, file_key }]`) to `folder`, never onto a file in
 *  `taken`. Resolves `{ copied: [{ from, to, made }], failed: [{ path, why }],
 *  cancelled }`; `onProgress` gets each `local_copy_progress` event. */
export async function startLocalCopies({ folder, demos, taken, onProgress }) {
  const unlisten = await listen('local_copy_progress', (event) => onProgress(event.payload)).catch((err) => {
    // The copies are made all the same, without their progress.
    console.error('Failed to listen to local_copy_progress:', err);
    return null;
  });
  try {
    return await invoke('start_local_copies', { folder, demos, taken })
      .catch((err) => {
        console.error("IPC Execution Error (start_local_copies):", err);
        throw err;
      });
  } finally {
    unlisten?.();
  }
}

export async function cancelLocalCopies() {
  return invoke('cancel_local_copies')
    .catch((err) => {
      console.error("IPC Execution Error (cancel_local_copies):", err);
      throw err;
    });
}

/** The language file a dod copy lacks (#925): `{ folder, language, needed,
 *  rename_from }`, or null when it has it (or is dod). Best-effort: null on
 *  error, which only leaves the warning out. */
export async function gameFolderLanguageFile(gamePath, folder) {
  return invoke('game_folder_language_file', { gamePath, folder })
    .catch((err) => {
      console.error("IPC Execution Error (game_folder_language_file):", err);
      return null;
    });
}

/** The PNGs in the game install's logos folder, for Configuration >
 *  Players' spray column (#428). Empty when they can't be listed. */
export async function listLogoPngs(gamePath, gameFolder) {
  return invoke('list_logo_pngs', { gamePath, gameFolder })
    .catch((err) => {
      console.error("IPC Execution Error (list_logo_pngs):", err);
      return [];
    });
}

/** The sprites in the game install's sprites folders (addon and game), for Configuration >
 *  Players' crosshair column (#428). Empty when they can't be listed. */
export async function listCrosshairSprites(gamePath, gameFolder) {
  return invoke('list_crosshair_sprites', { gamePath, gameFolder })
    .catch((err) => {
      console.error("IPC Execution Error (list_crosshair_sprites):", err);
      return [];
    });
}

/** One sprite's first frame, `{ width, height, rgba }` (base64 RGBA), for
 *  the crosshair tile picker. Null when it can't be read. */
export async function crosshairSpriteImage(gamePath, gameFolder, sprite) {
  return invoke('crosshair_sprite_image', { gamePath, gameFolder, sprite })
    .catch((err) => {
      console.error("IPC Execution Error (crosshair_sprite_image):", err);
      return null;
    });
}

/** "Add a crosshair file…" (#842): copies the sprite in `source` (a .spr, or
 *  the crosshair creator's .zip) into the install's addon sprites folder as
 *  customxhair-<name>.spr. `{ file }` on success, `{ error }` otherwise. */
export async function addCrosshairFile(gamePath, gameFolder, source, name) {
  return invoke('add_crosshair_file', { gamePath, gameFolder, source, name })
    .then((file) => ({ file }))
    .catch((err) => {
      console.error("IPC Execution Error (add_crosshair_file):", err);
      return { error: String(err) };
    });
}

/** Sends Configuration > Players' "Use in the game" box to every running
 *  game that takes commands (ds_player_overrides); how many did. */
export async function setPlayerOverrides(on) {
  return invoke('set_player_overrides', { on })
    .catch((err) => {
      console.error("IPC Execution Error (set_player_overrides):", err);
      return 0;
    });
}

/** Whether Studio still has to give the hints notice (#1819:
 *  ds_hud_hide_hints is ds_hud_hide_mg_hint, and ds_hud_hints_follow_ah 1
 *  lets _ah hide a demo's hints). True once. */
export async function takeHintsFollowAhNotice() {
  return invoke('take_hints_follow_ah_notice')
    .catch((err) => {
      console.error("IPC Execution Error (take_hints_follow_ah_notice):", err);
      return false;
    });
}

/** Whether the POV fallback spray was changed for the user and hasn't been
 *  said yet (#1322). True once. */
export async function takePovOwnSprayNotice() {
  return invoke('take_pov_own_spray_notice')
    .catch((err) => {
      console.error("IPC Execution Error (take_pov_own_spray_notice):", err);
      return false;
    });
}

/** The settings values this version couldn't read, as paths into the
 *  settings file (#1623), or null when it couldn't be asked. */
export async function unreadSettingsPaths() {
  return invoke('unread_settings_paths')
    .catch((err) => {
      console.error("IPC Execution Error (unread_settings_paths):", err);
      return null;
    });
}

/** Whether the settings file couldn't be read, so Studio started with a new
 *  install's settings: true once after the load, then false (#1820). */
export async function takeSettingsResetNotice() {
  return invoke('take_settings_reset_notice')
    .catch((err) => {
      console.error("IPC Execution Error (take_settings_reset_notice):", err);
      return false;
    });
}

export async function checkHlaeFfmpeg(hlaePath, ffmpegPath, hlPath = '') {
  return await invoke('check_hlae_ffmpeg', { hlaePath, ffmpegPath, hlPath })
    .catch((err) => {
      console.error("IPC Execution Error (check_hlae_ffmpeg):", err);
      throw err;
    });
}

/** Whether renders would find an FFmpeg with this override path (null: none
 *  picked). True when the look itself fails: the render then says why. */
export async function renderFfmpegFound(ffmpegPath) {
  return invoke('render_ffmpeg_found', { ffmpegPath })
    .catch((err) => {
      console.error("IPC Execution Error (render_ffmpeg_found):", err);
      logFrontendEvent(STRINGS.FINISH_NEEDS.lookFailedLog(err));
      return true;
    });
}

/**
 * Writes HLAE's `ffmpeg.ini` so it can find the FFmpeg the app already uses.
 * Never overwrites an existing one — the backend refuses and says why.
 */
export async function linkHlaeFfmpeg(hlaePath, ffmpegPath, elevated = false) {
  return await invoke('link_hlae_ffmpeg', { hlaePath, ffmpegPath, elevated })
    .catch((err) => {
      console.error("IPC Execution Error (link_hlae_ffmpeg):", err);
      showToast(STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_LINK_FAILED(err), 'error');
      throw err;
    });
}

export async function analyzeDemoFull(demoPath) {
  return await invoke('analyze_demo_full', { demoPath })
    .catch((err) => {
      console.error("IPC Execution Error (analyze_demo_full):", err);
      showToast(STRINGS.IPC.analysisError(err), 'error');
      throw err;
    });
}

/** Every Weapon variant's resolved display name, keyed by its raw JSON tag —
 *  same names native/src/patch/scanner.rs bakes into a kill streak's
 *  timeline text. Best-effort, same as isDebugBuild(): a fetch failure just
 *  means the analyzer pane's own name-derivation fallback stays in use. */
export async function getWeaponDisplayNames() {
  return invoke("get_weapon_display_names").catch((err) => {
    console.error("IPC Execution Error (get_weapon_display_names):", err);
    return {};
  });
}

// The map's overview image and placement for the kill map (#448), or null
// when there is none. A failure is logged and treated as "no overview" — the
// kill map's distance table still works without the image.
export async function loadMapOverview(gamePath, demoPath, mapName) {
  return invoke("load_map_overview", { gamePath: gamePath || null, demoPath, mapName }).catch((err) => {
    console.error("IPC Execution Error (load_map_overview):", err);
    return null;
  });
}

export async function startCaptureBatch(payload) {
  return invoke("start_capture_batch", { payload: payload })
    .catch((err) => {
      console.error("IPC Execution Error (start_capture_batch):", err);
      throw err;
    });
}

/** Watch in Game (#2113): plays one highlight in the game as its capture
 *  would look, without capturing it. Resolves `{ pid, launched }` once the
 *  game has it; each step comes as a `watch_progress` event, a failure too,
 *  so the rejection is rethrown for the caller only to end its wait. */
export async function watchInGame(payload) {
  return invoke("watch_in_game", { payload })
    .catch((err) => {
      console.error("IPC Execution Error (watch_in_game):", err);
      throw err;
    });
}

// ── OBS capture test (#646) ─────────────────────────────────────────────────
// Each rethrows: obs_capture_test.js shows the reason on its own panel.
function obsTestCall(command, args) {
  return invoke(command, args).catch((err) => {
    console.error(`IPC Execution Error (${command}):`, err);
    throw err;
  });
}

/** The test clip: `seconds` of the bundled demo (or of `demo`). */
export const obsTestClip = (seconds, demo) => obsTestCall('obs_test_clip', { seconds, demo: demo || null });
export const obsTestWatchStart = (host, port, password) => obsTestCall('obs_test_watch_start', { host, port, password });
/** Stops the watch, reads the take's video, returns `{ recording, file, verdict, game }`. */
export const obsTestAnalyze = (takeFolder, ffmpegPath, obsFps) => obsTestCall('obs_test_analyze', { takeFolder, ffmpegPath: ffmpegPath || null, obsFps });
export const obsTestCancel = () => obsTestCall('obs_test_cancel', {});
export const obsTestDeleteTake = (takeFolder) => obsTestCall('obs_test_delete_take', { takeFolder });

/** Starts the game on the demo of `streaks` (the original, or its trimmed
 *  or converted copy) and opens the in-game Highlights tab, which lists its
 *  highlights (#434). Resolves to the lines saying it plays a copy
 *  (`toastPreviewCopies`). Rejects, with a toast saying why, when the game can't
 *  play it: no hook DLL, or a path the game's console can't take (#2269). */
export async function launchDemoPreview(hlaePath, gamePath, streaks, goldsrcHooksDllPath) {
  return invoke("launch_demo_preview", { hlaePath, gamePath, streaks, goldsrcHooksDllPath })
    .catch((err) => {
      console.error("IPC Execution Error (launch_demo_preview):", previewErrorText(err));
      showToast(STRINGS.IPC.previewFailed(previewErrorText(err)), 'error');
      throw err;
    });
}

/** Launch Preview for a game that is already open (#413): sends the demo
 *  `launchDemoPreview` would play to the running game through its hook
 *  DLL's pipe instead of launching a second one. Resolves to
 *  `{ command, copies }`: the command sent and the lines saying it plays a
 *  copy (`toastPreviewCopies`), or `null` when no running game
 *  takes commands (not started by DoD Studio), so the caller can fall back to
 *  the "already running" prompt. A refusal rejects with `refused` set
 *  (`preview_error.js`), and offers no relaunch. */
export async function sendPreviewToRunningGame(hlaePath, gamePath, streaks, goldsrcHooksDllPath) {
  return invoke("send_preview_to_running_game", { hlaePath, gamePath, streaks, goldsrcHooksDllPath })
    .catch((err) => {
      console.error("IPC Execution Error (send_preview_to_running_game):", previewErrorText(err));
      showToast(STRINGS.IPC.previewFailed(previewErrorText(err)), 'error');
      throw err;
    });
}

/** Review highlights (#623): sends the highlights to the running game, or
 *  starts one. `fastForwardGap`: seconds between kills above which a gap
 *  plays fast, or null (#665). `startFrom`: the game starts at the first
 *  highlight at or after this demo time, or null for the first (#1142).
 *  `reviewId`: a number the review's `started` event says back.
 *  Resolves to `{ pid, launched, count }`. */
export async function startHighlightReview(highlights, fastForwardGap = null, startFrom = null, reviewId = 0) {
  return invoke("start_highlight_review", { highlights, fastForwardGap, startFrom, reviewId })
    .catch((err) => {
      console.error("IPC Execution Error (start_highlight_review):", err);
      showToast(STRINGS.IPC.reviewFailed(err), 'error', 8000);
      throw err;
    });
}

/** Tells the game what Studio is doing about its review request `id`
 *  (#1142): `text` shows on its Review tab. */
export async function gameReviewProgress(id, text) {
  return invoke("game_review_progress", { id, text })
    .catch((err) => {
      console.error("IPC Execution Error (game_review_progress):", err);
    });
}

/** Tells the game its review request `id` has started (`error` null) or
 *  why not (#1142). */
export async function gameReviewFinished(id, error = null) {
  return invoke("game_review_finished", { id, error })
    .catch((err) => {
      console.error("IPC Execution Error (game_review_finished):", err);
    });
}

/** Ends the review in the game; its answers so far are already in. */
export async function stopHighlightReview() {
  return invoke("stop_highlight_review")
    .catch((err) => {
      console.error("IPC Execution Error (stop_highlight_review):", err);
      throw err;
    });
}

/** The review library's saved marks (#848) for the demos with these
 *  `source_key`s: `{ [key]: { name, highlights: { [id]: entry } } }`. */
export async function reviewLibraryGet(keys) {
  return invoke("review_library_get", { keys })
    .catch((err) => {
      console.error("IPC Execution Error (review_library_get):", err);
      showToast(STRINGS.IPC.reviewLibraryFailed(err), 'error', 8000);
      throw err;
    });
}

/** Every mark in the review library, as reviewLibraryGet gives a demo's. */
export async function reviewLibraryAll() {
  return invoke("review_library_all")
    .catch((err) => {
      console.error("IPC Execution Error (review_library_all):", err);
      showToast(STRINGS.IPC.reviewLibraryFailed(err), 'error', 8000);
      throw err;
    });
}

/** Saves one demo's changed highlights to the review library (#848):
 *  `changes` maps a highlight id to its entry, or null to remove it. */
export async function reviewLibraryUpdate(key, name, changes) {
  return invoke("review_library_update", { key, name, changes })
    .catch((err) => {
      console.error("IPC Execution Error (review_library_update):", err);
      showToast(STRINGS.IPC.reviewLibraryFailed(err), 'error', 8000);
      throw err;
    });
}

/** True if an `hl.exe`/`hlae.exe` instance is already running — used as a
 *  pre-flight guard before `launchDemoPreview` so a stale HLAE session
 *  doesn't corrupt the preview's. */
// Resolves "not_running", "signed_out" or "ready"; "ready" when the check
// itself fails, so a broken check never blocks a launch.
export async function steamState() {
  return invoke("steam_state")
    .catch((err) => {
      console.error("IPC Execution Error (steam_state):", err);
      return "ready";
    });
}

export async function startSteam() {
  return invoke("start_steam")
    .catch((err) => {
      console.error("IPC Execution Error (start_steam):", err);
      showToast(String(err), 'error');
      throw err;
    });
}

export async function checkEngineProcesses() {
  return invoke("check_engine_processes")
    .catch((err) => {
      console.error("IPC Execution Error (check_engine_processes):", err);
      showToast(STRINGS.IPC.processCheckFailed(err), 'error');
      throw err;
    });
}

/** Whether a game is running and was started with the launch settings a
 *  launch would use now (#666): `{ state: 'none' }`, `{ state: 'match', pid }`
 *  or `{ state: 'mismatch', pid, running, wanted, differs }`. `request`
 *  carries settings not saved yet (`hlae_path`, `game_path`,
 *  `goldsrc_hooks_dll_path`, `resolution_width`, `resolution_height`);
 *  anything left out is the saved setting. Resolves null when the check
 *  itself fails, so a broken check never blocks a launch. */
export async function checkRunningGame(request = null) {
  return invoke("check_running_game", { request })
    .catch((err) => {
      console.error("IPC Execution Error (check_running_game):", err);
      return null;
    });
}

/** The open game a capture batch can run in instead of Force Relaunch
 *  (#725): its pid, or null when the batch needs a fresh game (the activity
 *  log says why). `request` as for checkRunningGame. Resolves null when the
 *  check itself fails, which leaves the usual Force Relaunch question. */
export async function runningGameForBatch(request, captureMode) {
  return invoke("running_game_for_batch", { request, captureMode })
    .catch((err) => {
      console.error("IPC Execution Error (running_game_for_batch):", err);
      return null;
    });
}

/** The refusal a capture batch with these paths would get for a missing hook
 *  DLL, or null when it's found (capture_guards.rs, #2409). Resolves null
 *  when the check itself fails: the batch's own guard still refuses. */
export async function hookDllMissing(hlaePath, goldsrcHooksDllPath) {
  return invoke("capture_hook_dll_missing", { hlaePath, goldsrcHooksDllPath })
    .catch((err) => {
      console.error("IPC Execution Error (capture_hook_dll_missing):", err);
      return null;
    });
}

/** Watch in Game's refusal for a missing hook DLL with these paths, or null
 *  when it's found (watch_in_game.rs, #2409). Resolves null when the check
 *  itself fails: the watch's own plan still refuses. */
export async function watchHookDllMissing(hlaePath, goldsrcHooksDllPath) {
  return invoke("watch_hook_dll_missing", { hlaePath, goldsrcHooksDllPath })
    .catch((err) => {
      console.error("IPC Execution Error (watch_hook_dll_missing):", err);
      return null;
    });
}

/** Launch Preview's refusal for a missing hook DLL with these paths, or
 *  null when it's found (demo_preview.rs, #2409). Resolves null when the
 *  check itself fails: the preview's own commands still refuse. */
export async function previewHookDllMissing(hlaePath, goldsrcHooksDllPath) {
  return invoke("preview_hook_dll_missing", { hlaePath, goldsrcHooksDllPath })
    .catch((err) => {
      console.error("IPC Execution Error (preview_hook_dll_missing):", err);
      return null;
    });
}

/** Review's refusal for a missing hook DLL with these paths, or null when
 *  it's found (review_manager.rs, #2273). Resolves null when the check
 *  itself fails: the review then goes on as before. */
export async function reviewHookDllMissing(hlaePath, goldsrcHooksDllPath) {
  return invoke("review_hook_dll_missing", { hlaePath, goldsrcHooksDllPath })
    .catch((err) => {
      console.error("IPC Execution Error (review_hook_dll_missing):", err);
      return null;
    });
}

/** Closes game `pid` and resolves once it has gone (#666). */
export async function closeRunningGame(pid) {
  return invoke("close_running_game", { pid })
    .catch((err) => {
      console.error("IPC Execution Error (close_running_game):", err);
      showToast(String(err), 'error', 8000);
      throw err;
    });
}

/** Launches HLAE against `hl.exe` directly with no demo loaded, applying the
 *  persisted resolution/HUD/init-command settings. */
export async function launchStandaloneGame() {
  return invoke("launch_standalone_game")
    .catch((err) => {
      console.error("IPC Execution Error (launch_standalone_game):", err);
      showToast(STRINGS.IPC.launchFailed(err), 'error');
      throw err;
    });
}

/** Reads a `.cfg` file's console commands (blank lines and full-line comments
 *  stripped) for the Commands tab's Import Config button — lets a manually
 *  exec'd movie config's lines land in Initial Commands directly, since
 *  STUFFTEXT there reliably wins over anything a config.cfg/movie.cfg sets. */
export async function readCfgCommands(path) {
  return invoke("read_cfg_commands", { path })
    .catch((err) => {
      console.error("IPC Execution Error (read_cfg_commands):", err);
      showToast(STRINGS.IPC.cfgImportFailed(err), 'error');
      throw err;
    });
}

/** Launches OBS Studio from the configured path, spawn-and-forget — no
 *  lifecycle tracking, OBS is the user's own software. */
export async function launchObs() {
  return invoke("launch_obs")
    .catch((err) => {
      console.error("IPC Execution Error (launch_obs):", err);
      throw err;
    });
}

/** Configuration's Test OBS Connection (#147): connects with `settings`
 *  (`{ host, port, password, gameWidth, gameHeight, obsCaptureFps,
 *  obsRecordingQuality, setUp }`) and resolves the report. Rejects with the
 *  backend's reason, which the panel shows. */
export async function obsTestConnection(settings) {
  return invoke("obs_test_connection", settings)
    .catch((err) => {
      console.error("IPC Execution Error (obs_test_connection):", err);
      throw err;
    });
}

/** Whether OBS is still recording a batch nobody is watching (Studio crashed
 *  mid-batch): `{ reachable, recording, directory, ours }` for `{ host, port,
 *  password }`. Rejects only when the check itself failed. */
export async function obsCheckOrphan(settings) {
  return invoke("obs_check_orphan", settings)
    .catch((err) => {
      console.error("IPC Execution Error (obs_check_orphan):", err);
      throw err;
    });
}

/** Stops that orphaned recording and moves its file into the take folder.
 *  Resolves the video's path, or "" when OBS had nothing left to stop. */
export async function obsRecoverOrphan(settings) {
  return invoke("obs_recover_orphan", settings)
    .catch((err) => {
      console.error("IPC Execution Error (obs_recover_orphan):", err);
      throw err;
    });
}

/** Aggressively kills any running `hl.exe`/`hlae.exe` instances. */
export async function killEngineProcesses() {
  return invoke("kill_engine_processes")
    .catch((err) => {
      console.error("IPC Execution Error (kill_engine_processes):", err);
      showToast(STRINGS.IPC.killEngineFailed(err), 'error');
      throw err;
    });
}


export async function cancelCaptureBatch() {
  return invoke("cancel_capture_batch")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_capture_batch):", err);
      throw err;
    });
}

/** Ends the running batch once its clip is done, or where it holds (resolves true). */
export async function stopBatchAfterClip() {
  return invoke("stop_batch_after_clip")
    .catch((err) => {
      console.error("IPC Execution Error (stop_batch_after_clip):", err);
      throw err;
    });
}

export async function calculateExportPoolSpace(paths) {
  return invoke("calculate_export_pool_space", { paths: paths })
    .catch((err) => {
      console.error("IPC Execution Error (calculate_export_pool_space):", err);
      throw err;
    });
}

/** The picture sizes the screen lists for the game, as `[width, height]`. */
export async function gameSizes() {
  return invoke("game_sizes")
    .catch((err) => {
      console.error("IPC Execution Error (game_sizes):", err);
      throw err;
    });
}

/** For each of `paths`, the folder its files' drive is mounted at (`F:\\`),
 *  past a junction or a `subst` drive (#2056), or null: a share, or a path
 *  Windows can't place. */
export async function captureFolderDrives(paths) {
  return invoke("capture_folder_drives", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (capture_folder_drives):", err);
      throw err;
    });
}

/** The capture folders' `{ free_bytes, usable_bytes }`: usable leaves out
 *  what "Keep free on the Windows drive" keeps there (#1430). */
export async function capturePoolRoom(paths) {
  return invoke("capture_pool_room", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (capture_pool_room):", err);
      throw err;
    });
}

/** Per-path reason a Capture Output entry isn't usable — "ok" | "not_absolute"
 *  | "malformed" | "not_found" | "not_a_directory". Only worth calling once
 *  the aggregate space check has already found a problem; a per-path OS stat
 *  isn't cheap enough to run on every keystroke. */
export async function diagnoseCaptureOutputPaths(paths) {
  return invoke("diagnose_capture_output_paths", { paths: paths })
    .catch((err) => {
      console.error("IPC Execution Error (diagnose_capture_output_paths):", err);
      throw err;
    });
}


export async function queueRenderBatch(payload) {
  // payload must match RenderBatchPayload:
  //   { render_directories, codec, custom_codec_args?, fps, ffmpeg_path? (a fallback only: Settings' is read at Start, #1658), export_directories, max_concurrent_renders }
  // Merges the scan into the queue (#772) and resolves to what changed:
  //   { total, added, refreshed, kept, gone, gone_queued, clears, pending, batches_ended, cancels } (ScanMergeSummary);
  //   `clears`, `batches_ended` and `cancels` are for Render While Capturing's Start (#2011, #2024);
  //   `batches_ended` is null when the scan left none of its takes Queued or Rendering.
  return invoke("queue_render_batch", { payload: payload })
    .catch((err) => {
      console.error("IPC Execution Error (queue_render_batch):", err);
      throw err;
    });
}

/** Starts the batch: every Queued row renders (#70). `handoff` (#1868) is
 *  Render While Capturing's, the finish step's and the Clips page's: a batch that already runs takes the clip, which
 *  is no error; any other Start while one runs is refused. `clearsSeen` is
 *  the `clears` of the queue's summary the hand-off just made, so a Clear
 *  Queue since then is refused in its own words (#2011); `endsSeen` and
 *  `cancelsSeen` are its `batches_ended` and `cancels`, so a batch that took
 *  the clip and ended before this Start is no failure (#2024). */
export async function startQueuedRender({ handoff = false, clearsSeen = null, endsSeen = null, cancelsSeen = null } = {}) {
  return invoke("start_queued_render", { handoff, clearsSeen, endsSeen, cancelsSeen })
    .catch((err) => {
      console.error("IPC Execution Error (start_queued_render):", err);
      throw err;
    });
}

/** Cancels several rows at once (#70): Rendering ones stop, Queued ones
 *  become Cancelled. */
export async function cancelRenderJobs(jobIds) {
  return invoke("cancel_render_jobs", { jobIds })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_render_jobs):", err);
      throw err;
    });
}

/** Cancels every Queued row; a Rendering one keeps going. The backend picks
 *  the rows under its lock, so a row that just started is never caught.
 *  Resolves to how many were cancelled. */
export async function cancelQueuedRenderJobs() {
  return invoke("cancel_queued_render_jobs")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_queued_render_jobs):", err);
      throw err;
    });
}

/** Requeues several Cancelled/Finished/Error rows at once (#70); resumes the
 *  scheduler if nothing is Rendering, like a single Reset. */
export async function resetRenderJobs(jobIds) {
  return invoke("reset_render_jobs", { jobIds })
    .catch((err) => {
      console.error("IPC Execution Error (reset_render_jobs):", err);
      throw err;
    });
}

/** Removes several rows at once (#70); a Rendering row stays. Resolves to
 *  how many went. */
export async function removeRenderJobs(jobIds) {
  return invoke("remove_render_jobs", { jobIds })
    .catch((err) => {
      console.error("IPC Execution Error (remove_render_jobs):", err);
      throw err;
    });
}

/** Clear Queue (#70): every row goes. With a batch running, its renders are
 *  cancelled and the list empties once they have stopped. */
export async function clearRenderQueue() {
  return invoke("clear_render_queue")
    .catch((err) => {
      console.error("IPC Execution Error (clear_render_queue):", err);
      throw err;
    });
}

export async function cancelRenderJob(jobId) {
  return invoke("cancel_render_job", { jobId })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_render_job):", err);
      throw err;
    });
}

export async function resetRenderJob(jobId) {
  return invoke("reset_render_job", { jobId })
    .catch((err) => {
      console.error("IPC Execution Error (reset_render_job):", err);
      throw err;
    });
}

/** Deletes one render job's row outright — no Reset back from this, unlike
 *  Cancel. Refused server-side for a Rendering job. */
export async function removeRenderJob(jobId) {
  return invoke("remove_render_job", { jobId })
    .catch((err) => {
      console.error("IPC Execution Error (remove_render_job):", err);
      throw err;
    });
}

/** Capture history (#439): per take folder, in order, whether it is still
 *  there and its renders. Resolves to `[{ exists, renders }]`, or null when
 *  the check failed (the list then says it couldn't look). */
export async function takeCaptureStates(takeFolders) {
  return invoke("take_capture_states", { takeFolders })
    .catch((err) => {
      console.error("IPC Execution Error (take_capture_states):", err);
      return null;
    });
}

/** Where each of the project's rendered `videos` (`videoToLocate`) is now (#1264),
 *  in order: its own path, the file of its name in a render export folder that is
 *  it, or null when missing. Resolves to null when the lookup failed. */
export async function locateRenderedVideos(videos) {
  return invoke("locate_rendered_videos", { videos })
    .catch((err) => {
      console.error("IPC Execution Error (locate_rendered_videos):", err);
      return null;
    });
}

/** Find Moved Videos (#1442): where each of the project's rendered `clips`
 *  (`{ take_key, started_unix_ms, stream, output_path, output_size_bytes,
 *  content_hash }`) is now, found by its DoD Studio tag in the render export
 *  folders and `extraFolder` (null for none). Resolves to the report
 *  (`{ clips: [{ path, found_by, size_bytes, content_hash }], files_checked,
 *  search_complete, stream_tags_written, stream_tags_failed }`); rejects with
 *  the reason when the picked folder isn't there. Sends
 *  `clip_relink_progress` while it runs. */
export async function relinkRenderedClips(clips, extraFolder) {
  return invoke("relink_rendered_clips", { clips, extraFolder })
    .catch((err) => {
      console.error("IPC Execution Error (relink_rendered_clips):", err);
      throw err;
    });
}

/** Find Moved Videos' Cancel (#1442): the running scan stops at its next
 *  clip or file and resolves with what it found. */
export async function cancelRelinkRenderedClips() {
  return invoke("cancel_relink_rendered_clips")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_relink_rendered_clips):", err);
    });
}

/** Delete Take (#644): checks each take folder and measures it for the
 *  confirm. Resolves to `[{ take_folder, take_key, size_bytes }]`; rejects
 *  with the reason when any take can't be deleted. */
export async function measureTakeFolders(takeFolders) {
  return invoke("measure_take_folders", { takeFolders })
    .catch((err) => {
      console.error("IPC Execution Error (measure_take_folders):", err);
      throw err;
    });
}

/** Delete Take (#644): sends the take folders to the Recycle Bin and takes
 *  their rows out of the list. Resolves to `{ deleted, failed }`. */
export async function deleteTakeFolders(takeFolders) {
  return invoke("delete_take_folders", { takeFolders })
    .catch((err) => {
      console.error("IPC Execution Error (delete_take_folders):", err);
      throw err;
    });
}

/** Tidy Take Folders (#1527): looks under `root` for take folders holding
 *  only dodstudio_take.json. Reads only. Resolves to
 *  `{ folders, left_alone, folders_checked }`; rejects with the reason the
 *  folder couldn't be looked in. */
export async function findJsonOnlyTakeFolders(root) {
  return invoke("find_json_only_take_folders", { root })
    .catch((err) => {
      console.error("IPC Execution Error (find_json_only_take_folders):", err);
      throw err;
    });
}

/** Tidy Take Folders (#1527): keeps each folder's record in app data and
 *  removes it. Resolves to `{ removed, sessions_removed, records_kept,
 *  failed }`; rejects while a capture may be running. */
export async function tidyJsonOnlyTakeFolders(root, folders) {
  return invoke("tidy_json_only_take_folders", { root, folders })
    .catch((err) => {
      console.error("IPC Execution Error (tidy_json_only_take_folders):", err);
      throw err;
    });
}

/** Tidy Take Folders (#1527): stops a running look at its next folder. */
export async function cancelTakeTidyLook() {
  return invoke("cancel_take_tidy_look")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_take_tidy_look):", err);
    });
}

/** Take pictures (#1069): makes a take stream's frames when they aren't
 *  cached yet and resolves to `{ uri, cached }`, the middle frame as a data
 *  URI. Rejects with "cancelled" when `cancelTakePreviews` stopped it. */
export async function takePreviewThumb(takeFolder, stream, fps) {
  return invoke("take_preview_thumb", { takeFolder, stream, fps })
    .catch((err) => {
      if (err !== 'cancelled') console.error("IPC Execution Error (take_preview_thumb):", err);
      throw err;
    });
}

/** Every frame of a take stream's contact sheet: `{ kind, duration_secs,
 *  fps, frames: [{ uri, frame, secs }] }`. */
export async function takePreviewSheet(takeFolder, stream, fps) {
  return invoke("take_preview_sheet", { takeFolder, stream, fps })
    .catch((err) => {
      console.error("IPC Execution Error (take_preview_sheet):", err);
      throw err;
    });
}

/** Stops the take-picture pass running now, if any. */
export async function cancelTakePreviews() {
  return invoke("cancel_take_previews")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_take_previews):", err);
      throw err;
    });
}

/** Take checks (#1084): checks a take stream's picture and sound, or reads
 *  back the results already made, and resolves to `{ findings: [{ check,
 *  cause, warn, at_secs, secs, count, share }], duration_secs, peak_db,
 *  rms_db, ... }`. Rejects with "cancelled" when `cancelTakeChecks` stopped
 *  it. */
export async function takeChecks(takeFolder, stream, fps) {
  return invoke("take_checks", { takeFolder, stream, fps })
    .catch((err) => {
      if (err !== 'cancelled') console.error("IPC Execution Error (take_checks):", err);
      throw err;
    });
}

/** Stops the take check running now, if any. */
export async function cancelTakeChecks() {
  return invoke("cancel_take_checks")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_take_checks):", err);
      throw err;
    });
}

export async function setRenderJobCodec(jobId, codec, customCodecArgs) {
  return invoke("set_render_job_codec", { jobId, codec, customCodecArgs: customCodecArgs ?? null })
    .catch((err) => {
      console.error("IPC Execution Error (set_render_job_codec):", err);
      throw err;
    });
}

export async function getExportPoolFreeGb(directories) {
  return invoke("get_export_pool_free_gb", { directories })
    .catch((err) => {
      console.error("IPC Execution Error (get_export_pool_free_gb):", err);
      return 0;
    });
}

/** Summed required-bytes estimate across every job still ahead of the export
 *  pool (Queued + Rendering, not Finished/Error/Cancelled). A loose upper
 *  bound, not a tight prediction — codec compression isn't known ahead of
 *  time (issue #119). */
export async function getRenderRequiredEstimateGb() {
  return invoke("get_render_required_estimate_gb")
    .catch((err) => {
      console.error("IPC Execution Error (get_render_required_estimate_gb):", err);
      return 0;
    });
}

export async function checkRenderAutosave() {
  return invoke("check_render_autosave")
    .catch((err) => {
      console.error("IPC Execution Error (check_render_autosave):", err);
      return null;
    });
}

export async function discardRenderAutosave() {
  return invoke("discard_render_autosave")
    .catch((err) => {
      console.error("IPC Execution Error (discard_render_autosave):", err);
      throw err;
    });
}

/** The render job list the backend holds (#771), for the Render tab on page
 *  load; null when the call fails. */
export async function getRenderJobs() {
  return invoke("get_render_jobs")
    .catch((err) => {
      console.error("IPC Execution Error (get_render_jobs):", err);
      return null;
    });
}

export async function recoverRenderBatch() {
  return invoke("recover_render_batch")
    .catch((err) => {
      console.error("IPC Execution Error (recover_render_batch):", err);
      throw err;
    });
}

export async function cancelScan(scanId) {
  return invoke("cancel_scan", { scanId })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_scan):", err);
      showToast(STRINGS.IPC.cancelScanError(err), 'error');
      throw err;
    });
}

export async function getSettings() {
  return invoke("get_settings")
    .catch((err) => {
      console.error("IPC Execution Error (get_settings):", err);
      showToast(STRINGS.IPC.settingsLoadFailed(err), 'error');
      throw err;
    });
}

export async function saveSettings(settings) {
  return invoke("save_settings", { settings })
    .catch((err) => {
      console.error("IPC Execution Error (save_settings):", err);
      showToast(STRINGS.IPC.settingsSaveFailed(err), 'error');
      throw err;
    });
}

// Demo Auditor › Duplicates (#844): `paths` plus every fixed drive when
// `allDrives`, in one key pass; copies in `queued` (the project's queue) or
// the install's game folder are listed first, as the ones to keep.
export async function runDemoAudit(paths, allDrives = false, queued = [], lookInZips = false) {
  return invoke("run_demo_audit", { paths, allDrives, queued, lookInZips })
    .catch((err) => {
      console.error("IPC Execution Error (run_demo_audit):", err);
      showToast(STRINGS.IPC.auditFailed(err), 'error');
      throw err;
    });
}

export async function listFixedDrives() {
  return invoke("list_fixed_drives")
    .catch((err) => {
      console.error("IPC Execution Error (list_fixed_drives):", err);
      throw err;
    });
}

// `copies` is `[{ path, keep }]`: each is deleted only once it matches its
// group's kept copy byte for byte. To the Recycle Bin unless `permanent`;
// resolves to `{ deleted, failed }`.
export async function deleteAuditFiles(copies, permanent = false) {
  return invoke("delete_audit_files", { copies, permanent })
    .catch((err) => {
      console.error("IPC Execution Error (delete_audit_files):", err);
      showToast(STRINGS.IPC.deletionFailed(err), 'error');
      throw err;
    });
}

export async function cancelAudit() {
  return invoke("cancel_audit")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_audit):", err);
      showToast(STRINGS.IPC.cancelAuditError(err), 'error');
      throw err;
    });
}

// ── Demo Auditor: Rename Demos (#469) ──────────────────────────────────────

export async function demoRenameList(folder) {
  return invoke("demo_rename_list", { folder })
    .catch((err) => {
      console.error("IPC Execution Error (demo_rename_list):", err);
      showToast(STRINGS.IPC.demoRenameListFailed(err), 'error');
      throw err;
    });
}

export async function demoRenameCancel() {
  return invoke("demo_rename_cancel")
    .catch((err) => {
      console.error("IPC Execution Error (demo_rename_cancel):", err);
      throw err;
    });
}

export async function demoRenameApply(renames) {
  return invoke("demo_rename_apply", { renames })
    .catch((err) => {
      console.error("IPC Execution Error (demo_rename_apply):", err);
      showToast(STRINGS.IPC.demoRenameFailed(err), 'error');
      throw err;
    });
}

export async function demoRenameUndo() {
  return invoke("demo_rename_undo")
    .catch((err) => {
      console.error("IPC Execution Error (demo_rename_undo):", err);
      showToast(STRINGS.IPC.demoRenameFailed(err), 'error');
      throw err;
    });
}

export async function demoRenameUndoable() {
  return invoke("demo_rename_undoable")
    .catch((err) => {
      console.error("IPC Execution Error (demo_rename_undoable):", err);
      return null;
    });
}

/** Which match and half each queued demo is (#685). `parseMissing` reads
 *  demos the analyzer cache doesn't have (about a second each); without it
 *  they are left out of the answer. */
export async function queueMatchGroups(paths, parseMissing = false) {
  return invoke("queue_match_groups", { paths, parseMissing })
    .catch((err) => {
      console.error("IPC Execution Error (queue_match_groups):", err);
      showToast(STRINGS.IPC.matchGroupsFailed(err), 'error');
      throw err;
    });
}

export async function queueMatchGroupsCancel() {
  return invoke("queue_match_groups_cancel")
    .catch((err) => {
      console.error("IPC Execution Error (queue_match_groups_cancel):", err);
      throw err;
    });
}

/** Picked demos on a map a session crashed on (#207). Never toasts: the
 *  warning it feeds is skipped when it fails. */
export async function crashMapWarnings(demoPaths) {
  return invoke("crash_map_warnings", { demoPaths })
    .catch((err) => {
      console.error("IPC Execution Error (crash_map_warnings):", err);
      throw err;
    });
}

/** The engine's MAX_PACKET_ENTITIES beside hl.exe (#207), or null. Never
 *  toasts: the warning it feeds simply assumes the pre-Anniversary 256. */
export async function enginePacketEntityLimit(gamePath) {
  return invoke("engine_packet_entity_limit", { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (engine_packet_entity_limit):", err);
      return null;
    });
}

/** The menu-size setting's state for an install (#985): `{ applies, on,
 *  foreign, path }`, or null when it can't be read (menu_scale_setting.js
 *  then disables the box). */
export async function menuScaleStatus(gamePath, gameFolder) {
  return invoke("menu_scale_status", { gamePath, gameFolder })
    .catch((err) => {
      console.error("IPC Execution Error (menu_scale_status):", err);
      return null;
    });
}

/** Writes or removes Studio's scheme copy in `<game>_addon\resource` (#985).
 *  Throws; the caller toasts and puts the box back. */
export async function setMenuScale(gamePath, gameFolder, on) {
  return invoke("set_menu_scale", { gamePath, gameFolder, on })
    .catch((err) => {
      console.error("IPC Execution Error (set_menu_scale):", err);
      throw err;
    });
}

// ── Combine Clips (#107) ───────────────────────────────────────────────────

export async function combinePlan(clips, ffmpegPath) {
  return invoke("combine_plan", { clips, ffmpegPath })
    .catch((err) => {
      console.error("IPC Execution Error (combine_plan):", err);
      throw err;
    });
}

export async function combineClips(clips, output, ffmpegPath) {
  return invoke("combine_clips", { clips, output, ffmpegPath })
    .catch((err) => {
      console.error("IPC Execution Error (combine_clips):", err);
      if (String(err) !== 'cancelled') showToast(STRINGS.IPC.combineFailed(err), 'error');
      throw err;
    });
}

export async function combineCancel() {
  return invoke("combine_cancel")
    .catch((err) => {
      console.error("IPC Execution Error (combine_cancel):", err);
      throw err;
    });
}

export async function revealInExplorer(path) {
  return invoke("reveal_in_explorer", { path })
    .catch((err) => {
      console.error("IPC Execution Error (reveal_in_explorer):", err);
      showToast(STRINGS.IPC.folderOpenFailed(err), 'error');
      throw err;
    });
}

/** Opens a finished video in the PC's own player. */
export async function playVideo(path) {
  return invoke("play_video", { path })
    .catch((err) => {
      console.error("IPC Execution Error (play_video):", err);
      showToast(STRINGS.IPC.videoPlayFailed(err), 'error');
      throw err;
    });
}

/** Opens Windows' Recycle Bin, where the Demo Auditor's deletes go. */
export async function openRecycleBin() {
  return invoke("open_recycle_bin")
    .catch((err) => {
      console.error("IPC Execution Error (open_recycle_bin):", err);
      showToast(STRINGS.IPC.folderOpenFailed(err), 'error');
    });
}

// NOTE: onRenderStatus and initRenderProgressListener have been intentionally
// removed from this module. render_pane.js registers 'render_jobs_snapshot'/
// 'render_batch_finished' listeners directly to avoid double-registration
// bugs (ipc_bridge.js must not create a second competing listener).

/** Lists the immediate subfolders and `.dem` files of `path` (drive roots
 *  when `path` is null/undefined) for the Demo Analyzer's folder/demo picker
 *  widgets. Errors (e.g. permission denied) are surfaced inline by the
 *  caller rather than as a global toast, since browsing into an
 *  inaccessible folder is an expected, recoverable event. */
// The Demo Analyzer's Cache all (#569). Starts a background run; progress
// comes as `demo_cache_progress` events.
export async function cacheDemos(paths) {
  return invoke("cache_demos", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (cache_demos):", err);
      throw err;
    });
}

export async function cancelDemoCache() {
  return invoke("cancel_demo_cache")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_demo_cache):", err);
    });
}

/** Find by Player (#2061): searches `request` ({ folders, query, kinds,
 *  readCloudOnly }) for demos a player is in. Resolves with the outcome
 *  (native::player_search::SearchOutcome); progress comes as
 *  `player_search_progress` events. Rejects when one is already running. */
export async function findDemosByPlayer(request) {
  return invoke("find_demos_by_player", { request })
    .catch((err) => {
      console.error("IPC Execution Error (find_demos_by_player):", err);
      throw err;
    });
}

/** Stops the running Find by Player search. */
export async function cancelPlayerSearch() {
  return invoke("cancel_player_search")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_player_search):", err);
    });
}

export async function browseDirectory(path) {
  return invoke("browse_directory", { path: path ?? null })
    .catch((err) => {
      console.error("IPC Execution Error (browse_directory):", err);
      throw err;
    });
}

/** The map and type from the start of each demo, `[{ path, map_name,
 *  demo_type }]`; a listing from browseDirectory leaves them out. */
export async function readDemoHeads(paths) {
  return invoke("read_demo_heads", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (read_demo_heads):", err);
      return [];
    });
}

export async function defaultBrowseDir() {
  return invoke("default_browse_dir")
    .catch((err) => {
      console.error("IPC Execution Error (default_browse_dir):", err);
      return null;
    });
}

/** Where a Browse dialog can start (#936): each path's state on disk, in
 *  order ({ path, is_file, exact, is_root } or null). [] on failure, so the
 *  dialog still opens, wherever Windows puts it. */
export async function pickPathStates(paths) {
  return invoke("pick_path_states", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (pick_path_states):", err);
      return [];
    });
}

/** The user's Videos, Documents and Program Files folders (#936). */
export async function pickUserFolders() {
  return invoke("pick_user_folders")
    .catch((err) => {
      console.error("IPC Execution Error (pick_user_folders):", err);
      return null;
    });
}

/** Whether one of Studio's dialog windows is on screen (dialog_wait.js). */
export async function fileDialogShown() {
  return invoke("file_dialog_shown")
    .catch((err) => {
      console.error("IPC Execution Error (file_dialog_shown):", err);
      // Treated as shown, so a failing check never leaves the notice up.
      return true;
    });
}

/** Non-recursive `.dem` count for a single folder — used by the Explorer
 *  sidebar's Quick Links rows (Pinned/Recent/Local). */
export async function countDemoFiles(path) {
  return invoke("count_demo_files_in_folder", { path })
    .catch((err) => {
      console.error("IPC Execution Error (count_demo_files_in_folder):", err);
      return 0;
    });
}

/** Bounded background scan (depth-4, 2000-folder cap) for folders containing
 *  at least one `.dem` file, rooted at `root` (or the default browse dir).
 *  Feeds the Explorer sidebar's "Local" Quick Links tier. */
/** Reads who is in each demo (#437, #174). Results arrive as `demo_players`
 *  events, one per demo; resolves with how many were read. `lane` is
 *  "analyzer" or "queue": a newer request stops an older one in the same
 *  lane only. Quiet on failure, since the list still works without it. */
export async function indexDemoPlayers(paths, requestId, lane) {
  return invoke("index_demo_players", { paths, requestId, lane })
    .catch((err) => {
      console.error("IPC Execution Error (index_demo_players):", err);
      return 0;
    });
}

/** Sorts a folder's demos for the player read without opening any (#992):
 *  `found` (players already cached, with them), `to_read`, and `in_cloud`
 *  (no cache entry, on a cloud drive: reading one could download it). With
 *  `logDrives`, the activity log says which drives those are on. Null on
 *  failure, so the caller reads every demo as before. */
export async function lookupDemoPlayers(paths, { logDrives }) {
  return invoke("lookup_demo_players", { paths, logDrives })
    .catch((err) => {
      console.error("IPC Execution Error (lookup_demo_players):", err);
      return null;
    });
}

/** Writes a text file the user picked a path for (#110's marker list).
 *  Goes through the same unscoped Rust write as Save Project, since the fs
 *  plugin can't reach paths a save dialog returns. */
export async function writeTextFile(path, contents) {
  return invoke("save_project_session", { path, contents })
    .catch((err) => {
      console.error("IPC Execution Error (save_project_session, text export):", err);
      throw err;
    });
}

/** Checks the takes of capture batches that ran while Studio was closed
 *  (#545). Resolves to `{ batches, waiting_for_game }`. */
export async function catchUpUnwatchedBatches() {
  return invoke("catch_up_unwatched_batches")
    .catch((err) => {
      console.error("IPC Execution Error (catch_up_unwatched_batches):", err);
      throw err;
    });
}

/** Looks again for the clips of the batches `sessionIds` that wait for a
 *  drive. Resolves to those batches, as catchUpUnwatchedBatches() does. */
export async function checkWaitingClips(sessionIds) {
  return invoke("check_waiting_clips", { sessionIds })
    .catch((err) => {
      console.error("IPC Execution Error (check_waiting_clips):", err);
      throw err;
    });
}

/** Gives up the clips of the batch `sessionId` that wait for a drive
 *  (catch_up_forget.js). Resolves to how many did. */
export async function forgetWaitingClips(sessionId) {
  return invoke("forget_waiting_clips", { sessionId })
    .catch((err) => {
      console.error("IPC Execution Error (forget_waiting_clips):", err);
      throw err;
    });
}

/** Tells the batch running now, if one is, that its project is saved in
 *  `path`, so it is marked there when Studio closes before it ends. The save
 *  itself is done: a failure is only logged. */
export async function setBatchProject(path) {
  return invoke("set_batch_project", { path })
    .catch((err) => {
      console.error("IPC Execution Error (set_batch_project):", err);
      logFrontendEvent(STRINGS.BATCH_CATCH_UP.projectNotNotedLog(err));
    });
}

/** The marks of the batches `sessionIds` are in their project's file, or the
 *  user chose not to save them: the next start doesn't make them again. */
export async function batchMarksSaved(sessionIds) {
  return invoke("batch_marks_saved", { sessionIds })
    .catch((err) => {
      console.error("IPC Execution Error (batch_marks_saved):", err);
      logFrontendEvent(STRINGS.BATCH_CATCH_UP.marksNotNotedLog(err));
    });
}

/** The batches whose marks never reached the project file at `projectPath`,
 *  as catchUpUnwatchedBatches gives them. */
export async function unsavedBatchMarks(projectPath) {
  return invoke("unsaved_batch_marks", { projectPath })
    .catch((err) => {
      console.error("IPC Execution Error (unsaved_batch_marks):", err);
      logFrontendEvent(STRINGS.BATCH_CATCH_UP.unsavedNotReadLog(err));
      return [];
    });
}

/** Where the running batch's start stands once it is no longer on its way
 *  to the game, or `timeoutMs` has passed (#545): 'preparing', 'pending',
 *  'sent', 'not_needed', 'needs_studio' (an OBS batch, at once: it can't go
 *  on without Studio, #1981), 'failed' or 'not_running'. */
export async function waitForBatchStart(timeoutMs) {
  return invoke("wait_for_batch_start", { timeoutMs })
    .catch((err) => {
      console.error("IPC Execution Error (wait_for_batch_start):", err);
      throw err;
    });
}

export async function scanDemoFolders(root) {
  return invoke("scan_demo_folders", { root: root ?? null })
    .catch((err) => {
      console.error("IPC Execution Error (scan_demo_folders):", err);
      return [];
    });
}

/** Checks `channel` ("stable" or "experimental") for a newer release. Resolves to
 *  `{ version, current_version, notes, pub_date }` or `null` when already
 *  up to date. See issue #133. */
export async function checkForUpdate(channel) {
  return invoke("check_for_update", { channel })
    .catch((err) => {
      console.error("IPC Execution Error (check_for_update):", err);
      showToast(STRINGS.IPC.updateCheckFailed(err), 'error');
      throw err;
    });
}

/** Has the backend ask GitHub for the newest HLAE, once a day at most (#1492).
 *  Resolves to true when it asked and found a version; a failed look is
 *  false, and the activity log's line is all that says so. */
export async function lookForNewerHlae() {
  return invoke("look_for_newer_hlae")
    .catch((err) => {
      console.error("IPC Execution Error (look_for_newer_hlae):", err);
      return false;
    });
}

/** The newer HLAE the last look found for the one at `hlaePath`:
 *  `{ latest, installed, tested, untested, url }`, or null. No network. */
export async function newerHlae(hlaePath) {
  return invoke("newer_hlae", { hlaePath })
    .then((newer) => newer ?? null)
    .catch((err) => {
      console.error("IPC Execution Error (newer_hlae):", err);
      return null;
    });
}

/** Downloads whatever update the last checkForUpdate() call found and keeps
 *  it for installUpdate() — throws if none is pending. Progress arrives via
 *  `update_download_progress`. A second call for the same version reuses the
 *  download. */
export async function downloadUpdate() {
  return invoke("download_update")
    .catch((err) => {
      console.error("IPC Execution Error (download_update):", err);
      showToast(STRINGS.IPC.updateInstallFailed(err), 'error');
      throw err;
    });
}

/** Installs the update downloadUpdate() kept: `update_installing`, then
 *  `update_ready`. On Windows the installer closes Studio, so it never
 *  returns there. Two calls, not one, so the frontend can ask about unsaved
 *  work again once the download ends (#2206). */
export async function installUpdate() {
  return invoke("install_update")
    .catch((err) => {
      console.error("IPC Execution Error (install_update):", err);
      showToast(STRINGS.IPC.updateInstallFailed(err), 'error');
      throw err;
    });
}

/** Earlier versions' release notes for the What's new window (#1013):
 *  `{ releases, from_cache, error }`. `offline` reads only the copy saved in
 *  the app's data folder. A failed GitHub read still resolves, with the saved
 *  copy and the reason; this resolves to null only if the backend fails. */
export async function releaseHistory(offline) {
  return invoke("release_history", { offline: Boolean(offline) })
    .catch((err) => {
      console.error("IPC Execution Error (release_history):", err);
      logFrontendEvent(STRINGS.WHATS_NEW.releaseListUnreadableLog(err));
      return null;
    });
}

/** Reads the actual compiled-in app version (Cargo.toml's `version`, stamped
 *  by the release workflows) — never hardcoded, so it always matches what
 *  was really built, whether that's a stable release, an experimental build,
 *  or a local `npm run tauri dev` session. Best-effort: a version label isn't
 *  worth interrupting the user over. */
export async function getAppVersion() {
  return getVersion().catch((err) => {
    console.error("IPC Execution Error (getVersion):", err);
    return null;
  });
}

/** Whether this binary was compiled with debug_assertions on — true for
 *  `tauri build --debug` (a real installed bundle, unlike `npm run tauri
 *  dev`), false for a genuine `--release` build. Best-effort, same as
 *  getAppVersion(): a mislabeled build kind isn't worth interrupting the
 *  user over. */
export async function isDebugBuild() {
  return invoke("is_debug_build").catch((err) => {
    console.error("IPC Execution Error (is_debug_build):", err);
    return false;
  });
}

/** The git branch of the source tree this build came from, or null when it
 *  wasn't built on this PC (every published installer). Best-effort, like
 *  isDebugBuild(): a missing branch only leaves it out of the window title. */
export async function localGitBranch() {
  return invoke("local_git_branch").catch((err) => {
    console.error("IPC Execution Error (local_git_branch):", err);
    return null;
  });
}

/** Whether this build uses Configuration's GoldSrc Hooks DLL override: a
 *  debug build or one made on this PC. An installed release always runs its
 *  bundled DLL. Best-effort: false on error, which only hides the row. */
export async function hookDllOverrideAllowed() {
  return invoke("hook_dll_override_allowed").catch((err) => {
    console.error("IPC Execution Error (hook_dll_override_allowed):", err);
    return false;
  });
}

/** Whether this build has the Demo Auditor (auditor_build.rs): one made on
 *  this PC. Best-effort: false on error, which only keeps the page shut. */
export async function demoAuditorAllowed() {
  return invoke("demo_auditor_allowed").catch((err) => {
    console.error("IPC Execution Error (demo_auditor_allowed):", err);
    return false;
  });
}

/** The test hook DLLs in the checkout's `local\` folder (hook_dll_list.rs):
 *  `{ folder, checkout_build, dlls: [{ label, path, modified_unix_secs }] }`.
 *  Best-effort: an empty list on error. */
/** The Half-Life installs on this PC (#931): `[{ name, path, hl_exe, build }]`,
 *  `build` 'anniversary', 'pre_anniversary' or null. `gamePath`, the hl.exe
 *  set now, adds its own Steam library. An empty list on error. */
export async function findInstalls(gamePath) {
  return invoke("find_installs", { gamePath: gamePath || '' }).catch((err) => {
    console.error("IPC Execution Error (find_installs):", err);
    return [];
  });
}

/** Whether the engine beside `gamePath` (hl.exe) is a build the hook DLL was
 *  checked against (native::sys::engine_build): `{ status: 'supported' }`,
 *  `{ status: 'unreadable' }` or `{ status: 'unsupported', differing: [file
 *  names], features: [ids], exe_build: { number, date } | null }`. Null on
 *  error, which warns about nothing. */
export async function checkEngineBuild(gamePath) {
  return invoke("check_engine_build", { gamePath }).catch((err) => {
    console.error("IPC Execution Error (check_engine_build):", err);
    return null;
  });
}

export async function listHookDlls() {
  return invoke("list_hook_dlls").catch((err) => {
    console.error("IPC Execution Error (list_hook_dlls):", err);
    return { folder: null, checkout_build: null, dlls: [] };
  });
}

export async function restartApp() {
  return invoke("restart_app")
    .catch((err) => {
      console.error("IPC Execution Error (restart_app):", err);
      throw err;
    });
}

/** What is built under `<game>/dod_addon/dodstudio_hd` (or `dod/` from before #415), and whether the upscaler is
 *  downloaded (#372). No toast: the HD page shows the error in place, and the
 *  common one (no Half-Life path yet) is a state, not a failure. */
export async function hdStatus(gamePath) {
  return invoke("hd_status", { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (hd_status):", err);
      throw err;
    });
}

/** Downloads the upscaler and style models, plus DoD Studio's own Python
 *  when the PC has none the build can use; progress arrives as
 *  `hd_setup_progress` events. `job` (download_progress.js `downloadJobId`)
 *  is what `hdCancel` stops it by (#1712). Rejects with "cancelled" after
 *  `hdCancel`, which the caller treats as an outcome, not an error. */
export async function hdSetupTools(job) {
  return invoke("hd_setup_tools", { job })
    .catch((err) => {
      console.error("IPC Execution Error (hd_setup_tools):", err);
      if (err !== "cancelled") showToast(STRINGS.IPC.hdSetupFailed(err), 'error');
      throw err;
    });
}

/** Runs the HD build scripts for `request` ({ styles, types }); progress
 *  arrives as `hd_build_progress` events. `job` (download_progress.js
 *  `downloadJobId`) is what `hdCancel` stops it by. Rejects with "cancelled"
 *  after `hdCancel`. */
export async function hdBuild(gamePath, request, job) {
  return invoke("hd_build", { gamePath, request, job })
    .catch((err) => {
      console.error("IPC Execution Error (hd_build):", err);
      if (err !== "cancelled") showToast(STRINGS.IPC.hdBuildFailed(err), 'error');
      throw err;
    });
}

/** The Blender page's status (#403): which Blender a step would run and its
 *  add-ons, plus the maps and HD styles to pick from. */
export async function blenderStatus(gamePath) {
  return invoke("blender_status", { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (blender_status):", err);
      showToast(STRINGS.IPC.blenderFailed(err), 'error');
      throw err;
    });
}

/** Copies the bundled VEGAS nameplate script into Documents\Vegas Script Menu
 *  (#429). Resolves to the installed file's path. */
export async function vegasInstallScript() {
  return invoke("vegas_install_script")
    .catch((err) => {
      console.error("IPC Execution Error (vegas_install_script):", err);
      showToast(STRINGS.IPC.vegasScriptFailed(err), 'error');
      throw err;
    });
}

/** Uses `path` (a blender.exe) from now on, or finds one again with null. */
export async function blenderSetExe(path) {
  return invoke("blender_set_exe", { path })
    .catch((err) => {
      console.error("IPC Execution Error (blender_set_exe):", err);
      showToast(STRINGS.IPC.blenderFailed(err), 'error');
      throw err;
    });
}

/** Runs one step of the Blender pipeline on `request.agr`; progress arrives as
 *  `blender_progress` events. Resolves to what the step made. */
export async function blenderRun(gamePath, request) {
  return invoke("blender_run", { gamePath, request })
    .catch((err) => {
      console.error("IPC Execution Error (blender_run):", err);
      if (err !== "cancelled") showToast(STRINGS.IPC.blenderFailed(err), 'error');
      throw err;
    });
}

/** Stops the running Blender step. */
export async function blenderCancel() {
  return invoke("blender_cancel")
    .catch((err) => {
      console.error("IPC Execution Error (blender_cancel):", err);
      throw err;
    });
}

/** Stops the download or build `job`, even one whose start has not reached
 *  the backend yet. */
export async function hdCancel(job) {
  return invoke("hd_cancel", { job })
    .catch((err) => {
      console.error("IPC Execution Error (hd_cancel):", err);
      throw err;
    });
}

/** Uses `path` (a folder with realesrgan-ncnn-vulkan.exe) for builds from
 *  now on, or goes back to finding one with `null`. */
export async function hdSetUpscaler(path) {
  return invoke("hd_set_upscaler", { path })
    .catch((err) => {
      console.error("IPC Execution Error (hd_set_upscaler):", err);
      showToast(STRINGS.IPC.hdUpscalerFailed(err), 'error');
      throw err;
    });
}

/** Uses `path` (a python.exe) for builds from now on, or goes back to
 *  finding one with `null`. */
export async function hdSetPython(path) {
  return invoke("hd_set_python", { path })
    .catch((err) => {
      console.error("IPC Execution Error (hd_set_python):", err);
      showToast(STRINGS.IPC.hdPythonFailed(err), 'error');
      throw err;
    });
}

/** { command, report }: the newest list `ds_debug_hd_misses` wrote to
 *  the hook log (null when there is none yet), and the command. No toast: the HD page shows the error in
 *  place. */
export async function hdMisses() {
  return invoke("hd_misses")
    .catch((err) => {
      console.error("IPC Execution Error (hd_misses):", err);
      throw err;
    });
}

/** Adds `name` to the install's my_styles.txt as `def` ({ kind: 'ai', model }
 *  / { kind: 'plain', sharpening } / { kind: 'blend', a, b, percent }), or
 *  changes it. */
export async function hdSaveStyle(gamePath, name, def) {
  return invoke("hd_save_style", { gamePath, name, def })
    .catch((err) => {
      console.error("IPC Execution Error (hd_save_style):", err);
      showToast(STRINGS.IPC.hdStyleFailed(err), 'error');
      throw err;
    });
}

/** Puts `text` in effect as the install's hd_maps.txt, or with `null`
 *  builds every map again (the list is set aside, not deleted). */
export async function hdSaveMapList(gamePath, text) {
  return invoke("hd_save_map_list", { gamePath, text })
    .catch((err) => {
      console.error("IPC Execution Error (hd_save_map_list):", err);
      showToast(STRINGS.IPC.hdMapListFailed(err), 'error');
      throw err;
    });
}

/** Which maps each style has map textures for (#426):
 *  native::hd::map_textures::WorldCoverage. The HD page shows a failure in
 *  its own coverage line, so there is no toast. */
export async function hdWorldCoverage(gamePath) {
  return invoke("hd_world_coverage", { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (hd_world_coverage):", err);
      throw err;
    });
}

/** Takes `name` out of the install's my_styles.txt. */
export async function hdRemoveStyle(gamePath, name) {
  return invoke("hd_remove_style", { gamePath, name })
    .catch((err) => {
      console.error("IPC Execution Error (hd_remove_style):", err);
      showToast(STRINGS.IPC.hdStyleFailed(err), 'error');
      throw err;
    });
}

/** Makes the style comparison sheet for `request` ({ maps, styles }; empty
 *  means picked for you / every style). Resolves { image (a data: URL),
 *  samples, maps, skipped }. */
export async function hdPreview(gamePath, request) {
  return invoke("hd_preview", { gamePath, request })
    .catch((err) => {
      console.error("IPC Execution Error (hd_preview):", err);
      showToast(STRINGS.IPC.hdPreviewFailed(err), 'error');
      throw err;
    });
}

// ── Overviews page (#371) ────────────────────────────────────────────────

/** Half-Life installs with Day of Defeat; `gamePath` is Configuration's hl.exe. */
export async function overviewInstalls(gamePath) {
  return invoke("overview_installs", { gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (overview_installs):", err);
      throw err;
    });
}

/** The maps in an install, and which overview each has. */
export async function overviewMaps(install) {
  return invoke("overview_maps", { install })
    .catch((err) => {
      console.error("IPC Execution Error (overview_maps):", err);
      throw err;
    });
}

/** What to draw for one map: floors, areas, water, capture zones, flags, spawns. */
export async function overviewScene(install, map) {
  return invoke("overview_scene", { install, map })
    .catch((err) => {
      console.error("IPC Execution Error (overview_scene):", err);
      showToast(STRINGS.IPC.overviewFailed(err), 'error');
      throw err;
    });
}

export async function overviewFlagIcons(install, map) {
  return invoke("overview_flag_icons", { install, map })
    .catch((err) => {
      console.error("IPC Execution Error (overview_flag_icons):", err);
      throw err;
    });
}

export async function overviewScreenHeight() {
  return invoke("overview_screen_height")
    .catch((err) => {
      console.error("IPC Execution Error (overview_screen_height):", err);
      return null;
    });
}

/** `{ edits, set_aside }`: the map's edits, and where a file of them that
 *  can't be read was put. Throws when the file is there and can't be opened. */
export async function overviewLoadEdits(map, install) {
  return invoke("overview_load_edits", { map, install })
    .catch((err) => {
      console.error("IPC Execution Error (overview_load_edits):", err);
      showToast(STRINGS.OVERVIEWS.editsNotOpened(map, err), 'error');
      throw err;
    });
}

export async function overviewSaveEdits(map, edits) {
  return invoke("overview_save_edits", { map, edits })
    .catch((err) => {
      console.error("IPC Execution Error (overview_save_edits):", err);
      throw err;
    });
}

export async function overviewResetEdits(map) {
  return invoke("overview_reset_edits", { map })
    .catch((err) => {
      console.error("IPC Execution Error (overview_reset_edits):", err);
      throw err;
    });
}

/** Writes the finished overview; resolves with the files written and backed up. */
export async function overviewExport(request) {
  return invoke("overview_export", { request })
    .catch((err) => {
      console.error("IPC Execution Error (overview_export):", err);
      showToast(STRINGS.IPC.overviewSaveFailed(err), 'error');
      throw err;
    });
}

/** Writes the high-quality copy (`<map>_hd.tga`) DoD Studio's hook tiles from.
 *  The pixels go as the raw body: 48 MB at 4096x3072 is too big for JSON.
 *  Answers `{ written, backed_up, removed }`, as `overviewExport` does. */
export async function overviewExportHd(meta, rgba) {
  return invoke("overview_export_hd", rgba, {
    headers: { 'x-overview': encodeURIComponent(JSON.stringify(meta)) },
  })
    .catch((err) => {
      console.error("IPC Execution Error (overview_export_hd):", err);
      showToast(STRINGS.IPC.overviewSaveFailed(err), 'error');
      throw err;
    });
}

// ── Demo Auditor: Split Maps (#624) ─────────────────────────────────────────

export async function findMultiMapDemos(folder, recursive) {
  return invoke("find_multi_map_demos_cmd", { folder, recursive })
    .catch((err) => {
      console.error("IPC Execution Error (find_multi_map_demos_cmd):", err);
      throw err;
    });
}

export async function cancelMultiMapScan() {
  return invoke("cancel_multi_map_scan")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_multi_map_scan):", err);
      throw err;
    });
}

export async function demoMapSegments(path) {
  return invoke("demo_map_segments", { path })
    .catch((err) => {
      console.error("IPC Execution Error (demo_map_segments):", err);
      throw err;
    });
}

export async function splitDemoMaps(path, keep) {
  return invoke("split_demo_maps", { path, keep })
    .catch((err) => {
      console.error("IPC Execution Error (split_demo_maps):", err);
      throw err;
    });
}

// Stops a running Split Checked Maps at its next step (#844).
export async function cancelDemoSplit(path) {
  return invoke("cancel_demo_split", { path })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_demo_split):", err);
      throw err;
    });
}

// Split now (#217): every map at least `minSeconds` long, one parse; resolves native's SplitDone, with the maps left out (#2368).
export async function splitDemoAuto(path, minSeconds) {
  return invoke("split_demo_auto", { path, minSeconds })
    .catch((err) => {
      console.error("IPC Execution Error (split_demo_auto):", err);
      throw err;
    });
}

// #15: damaged demos (demo_repair_manager.rs).
export async function findDamagedDemos(folder, recursive) {
  return invoke("find_damaged_demos_cmd", { folder, recursive })
    .catch((err) => {
      console.error("IPC Execution Error (find_damaged_demos_cmd):", err);
      throw err;
    });
}

export async function cancelDamagedScan() {
  return invoke("cancel_damaged_scan")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_damaged_scan):", err);
      throw err;
    });
}

/** Repairs the demo at `path` into `<name>_repaired.dem` beside it; resolves
 *  its RepairResult. Progress arrives as `repair_progress` events. Rejects
 *  with a RepairError (repair_error.js), which reads as its text. */
export async function repairDemo(path) {
  return invoke("repair_demo_cmd", { path })
    .catch((err) => {
      console.error("IPC Execution Error (repair_demo_cmd):", err);
      throw repairError(err);
    });
}

export async function cancelDemoRepair(path) {
  return invoke("cancel_demo_repair", { path })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_demo_repair):", err);
      throw err;
    });
}

// Whether a repair of the demo at `path` has a break to cut out, and every
// map it recorded, read past the damage (#15): `{ repairable, maps,
// no_directory, cut_at_hole, missing_end }`: `no_directory` true for a file cut off
// before its end, `cut_at_hole` when that cut is also its first hole, not a
// gap ahead of it (#1983), `missing_end` when it took the end of a recording
// that was finished, which a new copy of the demo can bring back.
export async function demoRepairable(path) {
  return invoke("demo_repairable", { path })
    .catch((err) => {
      console.error("IPC Execution Error (demo_repairable):", err);
      throw err;
    });
}

// Tries a repair of the damaged demo at `path` in memory (#2299): resolves
// `{ tickrate, streaks }`, the highlights with a kill after `damageSecs` (the demo's
// damage.read_up_to_secs), or null when nothing after it can be read or the try was
// stopped. Progress arrives as `after_damage_progress` events with its `tryId`.
export async function highlightsAfterDamage({ tryId, path, damageSecs, gamePath = undefined }) {
  return invoke("highlights_after_damage", { tryId, path, damageSecs, gamePath })
    .catch((err) => {
      console.error("IPC Execution Error (highlights_after_damage):", err);
      throw err;
    });
}

export async function cancelHighlightsAfterDamage(tryId) {
  return invoke("cancel_highlights_after_damage", { tryId })
    .catch((err) => {
      console.error("IPC Execution Error (cancel_highlights_after_damage):", err);
      throw err;
    });
}

// Of `paths`, the demos cut off before their end (#1983): no directory, so
// the console's playdemo refuses them until they are repaired (viewdemo
// plays each up to its cut): `[{ path, missing_end }]`, as above.
export async function demosWithoutDirectory(paths) {
  return invoke("demos_without_directory", { paths })
    .catch((err) => {
      console.error("IPC Execution Error (demos_without_directory):", err);
      throw err;
    });
}

/** The protocol-47 demos in `folder` and the converted ones Undo can put
 *  back (#1553): `{ old, converted }`. Progress: `p47_scan_progress`. */
export async function findProtocol47Demos(folder, recursive) {
  return invoke("find_protocol47_demos_cmd", { folder, recursive })
    .catch((err) => {
      console.error("IPC Execution Error (find_protocol47_demos_cmd):", err);
      throw err;
    });
}

export async function cancelProtocol47Scan() {
  return invoke("cancel_protocol47_scan")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_protocol47_scan):", err);
      throw err;
    });
}

/** Converts each pick (`{ path, twin }`) in place; resolves the run's
 *  Outcome. Progress: `p47_convert_progress`. */
export async function convertProtocol47Demos(picks) {
  return invoke("convert_protocol47_demos_cmd", { picks })
    .catch((err) => {
      console.error("IPC Execution Error (convert_protocol47_demos_cmd):", err);
      throw err;
    });
}

/** Stops the running protocol-47 Convert or Undo after the demo it is on. */
export async function cancelProtocol47Run() {
  return invoke("cancel_protocol47_run")
    .catch((err) => {
      console.error("IPC Execution Error (cancel_protocol47_run):", err);
      throw err;
    });
}

/** Stops offering Undo for `demos` (converted, or a convert cut short that
 *  waits), each `{ path, record, index }` as listed, so the right stick's
 *  entry is forgotten (#1561); their files stay as they are. Resolves how
 *  many were found. */
export async function forgetProtocol47Convert(demos) {
  return invoke("forget_protocol47_convert_cmd", { demos })
    .catch((err) => {
      console.error("IPC Execution Error (forget_protocol47_convert_cmd):", err);
      throw err;
    });
}

/** Puts converted demos back: the last batch (`demos` null) or `demos`,
 *  each `{ path, record, index }` as listed (#1561). Resolves the run's
 *  Outcome. */
export async function undoProtocol47Convert(demos = null) {
  const request = demos ? { kind: 'demos', demos } : { kind: 'last_batch' };
  return invoke("undo_protocol47_convert_cmd", { request })
    .catch((err) => {
      console.error("IPC Execution Error (undo_protocol47_convert_cmd):", err);
      throw err;
    });
}

/** The batch Undo Last Convert would put back, or null. */
export async function protocol47Undoable() {
  return invoke("protocol47_undoable_cmd")
    .catch((err) => {
      console.error("IPC Execution Error (protocol47_undoable_cmd):", err);
      throw err;
    });
}

/** The last check of earlier converts cut short, once (then cleared):
 *  `{ converted, put_back, changed, waiting: [{ path, why }] }`, or null.
 *  `p47_recovered` says one is ready. */
export async function takeProtocol47Recovery() {
  return invoke("take_protocol47_recovery_cmd")
    .catch((err) => {
      console.error("IPC Execution Error (take_protocol47_recovery_cmd):", err);
      throw err;
    });
}

// Whether a multi-map demo's maps were already split next to it:
// `{ split, files }` (split_status.js).
export async function demoSplitStatus(path, maps, minSeconds) {
  return invoke("demo_split_status", { path, maps, minSeconds })
    .catch((err) => {
      console.error("IPC Execution Error (demo_split_status):", err);
      throw err;
    });
}

/** Help > Report a problem (#934): the files a report can attach,
 *  `{ files: [{ path, name, kind, size_bytes, kept_bytes, modified_unix_secs }],
 *  desktop_dir }`. An empty list on error, which the dialog says. */
export async function reportFiles() {
  return invoke("report_files").catch((err) => {
    console.error("IPC Execution Error (report_files):", err);
    return { files: [], desktop_dir: null };
  });
}

/** Checks the ticked files at `paths` again just before a save:
 *  `{ files: [...], missing: [name] }`, the files with their sizes now and
 *  the names of any gone. Throws the backend's error, so the save says it
 *  failed rather than saving a list it could not check. */
export async function reportCheckFiles(paths) {
  return invoke("report_check_files", { paths }).catch((err) => {
    console.error("IPC Execution Error (report_check_files):", err);
    throw err;
  });
}

/** The versions a report carries: `{ studio, channel, engine, hlae,
 *  windows }`, or null on error (the report then says unknown). */
export async function reportVersions() {
  return invoke("report_versions").catch((err) => {
    console.error("IPC Execution Error (report_versions):", err);
    return null;
  });
}

/** Saves a report's zip to `dest` with the files at `paths`:
 *  `{ zip_bytes, files, cut_logs }`. `onProgress` gets `{ done_bytes,
 *  total_bytes, file }` while it runs. Throws the backend's error text. */
export async function saveProblemReport({ reportText, paths, dest }, onProgress) {
  return invokeWithProgress("save_problem_report", { reportText, paths, dest }, 'report_progress', onProgress);
}

/** Runs `invoke(cmd, args)` with `onProgress` getting each `event`'s payload
 *  meanwhile, and throws the backend's error text. Without the listener the
 *  command still runs and its end is still shown; only the bar's steps are
 *  lost. */
async function invokeWithProgress(cmd, args, event, onProgress) {
  const unlisten = await listen(event, (e) => onProgress?.(e.payload || {})).catch(() => null);
  try {
    return await invoke(cmd, args).catch((err) => {
      console.error(`IPC Execution Error (${cmd}):`, err);
      throw err;
    });
  } finally {
    unlisten?.();
  }
}

/** Gets a report ready to send, without sending it (#2147): `{ id,
 *  total_bytes, zip_path, files: [name], left_out: { name, size_bytes } |
 *  null }`. `request` is report_send_logic.js' sendRequest(). `onProgress`
 *  gets `{ done_bytes, total_bytes, file }`. Throws the backend's error. */
export async function prepareReport(request, onProgress) {
  return invokeWithProgress("prepare_report", { request }, 'report_progress', onProgress);
}

/** Removes the ready report `id`. Throws the backend's error. */
export async function discardReadyReport(id) {
  return invoke("discard_ready_report", { id }).catch((err) => {
    console.error("IPC Execution Error (discard_ready_report):", err);
    throw err;
  });
}

/** Sends the ready report `id`: `{ status: 'sent' | 'not_yet' | 'refused' |
 *  'no_longer_waiting', reason, wait_secs, detail }`. One that is 'not_yet' is
 *  kept and listed by waitingReports(). `onProgress` gets `{ id, sent_bytes,
 *  total_bytes }`, also for another report being sent. Throws when nothing
 *  could be sent. */
export async function sendReadyReport(id, onProgress) {
  return invokeWithProgress("send_ready_report", { id }, 'report_send_progress', onProgress);
}

/** Sends the waiting report `id` now; as sendReadyReport(). */
export async function sendWaitingReport(id, onProgress) {
  return invokeWithProgress("send_waiting_report", { id }, 'report_send_progress', onProgress);
}

/** The reports that were sent but haven't arrived: `[{ id, title,
 *  written_unix_secs }]`, oldest first. An empty list on error. */
export async function waitingReports() {
  return invoke("waiting_reports").catch((err) => {
    console.error("IPC Execution Error (waiting_reports):", err);
    return [];
  });
}

/** Removes the waiting report `id`. Throws the backend's error. */
export async function deleteWaitingReport(id) {
  return invoke("delete_waiting_report", { id }).catch((err) => {
    console.error("IPC Execution Error (delete_waiting_report):", err);
    throw err;
  });
}

/** Studio's start: sends the waiting reports and resolves `{ sent, refused,
 *  dropped }`: the ones that arrived, and the ones removed because they were
 *  refused or waited too long. Throws the backend's error. */
export async function sendWaitingReports() {
  return invoke("send_waiting_reports").catch((err) => {
    console.error("IPC Execution Error (send_waiting_reports):", err);
    throw err;
  });
}

/** The crashes Studio asks the user to report: looks for new ones and
 *  returns `{ prompt: 'ask' | 'off', pending: [{ id, source: 'game' |
 *  'studio', at_unix_secs, detail, dump }] }`, oldest first. Null on error:
 *  nothing is asked then, and the look happens again later. */
export async function crashNotices() {
  return invoke("crash_notices").catch((err) => {
    console.error("IPC Execution Error (crash_notices):", err);
    return null;
  });
}

/** The user reviewed or set aside the crash `id`. Throws the backend's
 *  error. */
export async function dismissCrashNotice(id) {
  return invoke("dismiss_crash_notice", { id }).catch((err) => {
    console.error("IPC Execution Error (dismiss_crash_notice):", err);
    throw err;
  });
}

/** Whether to ask about crashes: 'ask' or 'off'. Throws the backend's
 *  error. */
export async function setCrashPrompt(prompt) {
  return invoke("set_crash_prompt", { prompt }).catch((err) => {
    console.error("IPC Execution Error (set_crash_prompt):", err);
    throw err;
  });
}
