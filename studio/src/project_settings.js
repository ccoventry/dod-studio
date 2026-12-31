// project_settings.js
// The open project's own settings (#1085, build plan step 4): its `settings`
// block, kept here while the project is open, and what every reader asks for
// the value a capture, launch or render uses (effectiveSettings). The rules
// are project_settings_logic.js's; this holds the state.
//
// Until the Project settings page exists (plan step 6), Configuration still
// changes a project's settings: an edit there is saved as the app's value, as
// always, and copied into the open project too (noteFormSaved). The project's
// values themselves never go into the form, which would make them the app's.
//
// One project is open per window, so the block lives at module level, like
// clip_name_ui.js's template; project_session.js opens, saves and clears it
// through createProjectSettings.

import { logFrontendEvent } from './ipc_bridge.js';
import {
  resolveSettings, blockFromForm, followFormEdits, keysDifferingFromForm, madeWithOf,
} from './project_settings_logic.js';
import {
  projectSettingsCopiedLine, projectSettingsDifferLine, projectSettingsFollowedLine, projectSettingsFromSnapshotLine,
} from './project_log.js';
import { snapshotInEffect, blockFromSnapshot, startSnapshot } from './project_settings_snapshot.js';
import { sendProjectFolders, sendProjectFoldersSoon, sendProjectRename, resetProjectFolders } from './project_folders.js';
import { samePath } from './path_display.js';

// The open project's block, or null when no project is open or a new one
// hasn't been saved yet: everything then resolves to the form, as before #1085.
let block = null;
// Names the open project to the backend, which keeps each one's folders and
// which renders are its (project_folders.js): its file, or an id of its own
// from its first save until that has written one.
let projectKey = null;
let keyIsFile = false;
// Counts the projects this window opened, closed or saved for the first time:
// one that is renamed or saved elsewhere keeps its number, unlike its key.
let projectNumber = 0;
// Whether an edit in the form reaches the open project (editFormOnly).
let formIsFollowed = true;
// This PC's id (settings.json's `pc_id`), the key of the block's folders.
let pcId = '';
// The settings payload the form last held, to tell what an edit changed.
let formAtLastLook = null;
// settings_sync.js's reader of the form, as the settings file's values.
let readForm = null;
// The open session's markProjectDirty.
let markDirty = () => {};
// Told when a value in effect may have changed: a project opened or closed,
// or a Configuration edit reached the open one.
const inEffectListeners = new Set();

/** Registers `listener()`, called after the settings in effect may have
 *  changed, so what is drawn from them (the launch guard and the setup
 *  strip, the free space of the folders) is drawn again. Returns a function
 *  that takes it off again. */
export function onSettingsInEffectChange(listener) {
  inEffectListeners.add(listener);
  return () => inEffectListeners.delete(listener);
}

/** What follows any change to the open block: its folders reach the backend
 *  and what is drawn from it is drawn again. */
function blockChanged() {
  sendProjectFolders(projectKey, block, pcId);
  inEffectListeners.forEach((listener) => listener());
}

/** Generates an id nothing else has: for a PC that has none, and for a
 *  project with no file yet. */
const newId = () => globalThis.crypto?.randomUUID?.() || `pc-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;

/**
 * Takes this PC's id from the loaded settings file, or makes one for a file
 * that has none. Returns true when it made one: the caller saves the settings
 * then, so the id is the same next time.
 */
export function loadPcId(saved) {
  const id = typeof saved === 'string' ? saved.trim() : '';
  pcId = id || newId();
  return !id;
}

/** This PC's id, for the settings file. */
export function getPcId() {
  return pcId;
}

/** settings_sync.js hands over its reader of the form: a function returning
 *  the settings payload persistAppSettings would save. */
export function setFormReader(reader) {
  readForm = reader;
}

/** `form` (settings-file keys) with the open project's values over it: what
 *  a capture, a launch or a render uses. See resolveSettings. */
export function effectiveSettings(form) {
  return resolveSettings(form, block, pcId);
}

/** The value in effect for one setting whose form value is `formValue`. */
export function effectiveSetting(key, formValue) {
  return effectiveSettings({ [key]: formValue })[key];
}

/**
 * `request` (a launch request, or null) with the open project's window size
 * in, so Launch Game, Launch Preview, Review and the running-game check start
 * or keep the game at the size a batch would use. Unchanged with no project
 * block; the backend then takes the saved settings' size, as before.
 */
export function withProjectLaunchSize(request) {
  if (!block) return request;
  const size = effectiveSettings({ resolution_width: undefined, resolution_height: undefined });
  const sized = { ...(request || {}) };
  if (size.resolution_width !== undefined && sized.resolution_width == null) sized.resolution_width = size.resolution_width;
  if (size.resolution_height !== undefined && sized.resolution_height == null) sized.resolution_height = size.resolution_height;
  return sized;
}

// The settings Configuration edits changed in the open project since the log
// last said so: a field saves at every key press, the log says it once the
// typing settles.
const FOLLOWED_LOG_MS = 1000;
const followedKeys = new Set();
let followedTimer = null;

function logFollowed() {
  if (followedTimer !== null) clearTimeout(followedTimer);
  followedTimer = null;
  if (followedKeys.size === 0) return;
  logFrontendEvent(projectSettingsFollowedLine([...followedKeys]));
  followedKeys.clear();
}

function logFollowedSoon(keys) {
  keys.forEach((key) => followedKeys.add(key));
  if (followedTimer !== null) clearTimeout(followedTimer);
  followedTimer = setTimeout(logFollowed, FOLLOWED_LOG_MS);
}

/** Copies the owned values that differ from `before` to `after` (settings
 *  payloads) into the open project, which is then unsaved. */
function followEdits(before, after) {
  const { block: next, changed } = followFormEdits(block, before, after, pcId);
  if (changed.length === 0) return;
  block = next;
  logFollowedSoon(changed);
  sendProjectFoldersSoon(() => [projectKey, block, pcId]);
  markDirty();
  // The field's own listeners may have read the project's old value: a save
  // runs after them for some fields.
  inEffectListeners.forEach((listener) => listener());
}

/**
 * Sets `key` to `value` in the open project, if one is open: for a button
 * that writes a Configuration field. The form's own save can't be relied on
 * for it, since a field that already shows `value` hasn't changed.
 */
export function setOpenProjectSetting(key, value) {
  if (block && effectiveSetting(key, undefined) !== value) followEdits({}, { [key]: value });
}

/**
 * settings_sync.js calls this with each settings payload it saves. An owned
 * value that changed since the form was last read goes into the open
 * project too, which is then unsaved (followFormEdits).
 */
export function noteFormSaved(payload) {
  const before = formAtLastLook;
  lookAt(payload);
  if (block && before && formIsFollowed) followEdits(before, payload);
}

/** Runs `edit()`, which writes Configuration's fields, without copying what they
 *  save meanwhile into the open project: for a value that is the app's alone. */
export function editFormOnly(edit) {
  formIsFollowed = false;
  try {
    edit();
  } finally {
    formIsFollowed = true;
  }
}

/** Tells whether the project open now is the one that was open at an earlier call:
 *  the answers are the same then, however it was renamed since. */
export const openProjectNumber = () => projectNumber;

/** Keeps `form` as what the form last held. A copy: the folder lists are changed in
 *  place (list_editor.js), and an edit would otherwise look like no change. */
function lookAt(form) {
  formAtLastLook = form && JSON.parse(JSON.stringify(form));
}

/** The form now, as the settings file's values, or null before settings_sync
 *  has handed its reader over. */
function formNow() {
  return readForm ? readForm() : null;
}

/** Keeps the form as it is now as the snapshot older projects start from,
 *  unless one was taken before (project_settings_snapshot.js), and tells the
 *  backend no project is open yet: after a page reload it still holds the one
 *  that was. main.js calls it once, as soon as the settings are in the form. */
export function startProjectSettings() {
  resetProjectFolders();
  sendProjectFolders(projectKey, block, pcId);
  return startSnapshot(formNow);
}

/**
 * The open session's side: `markDirty()` marks the project unsaved.
 * @returns {{
 *   snapshotFor: (raw: object|undefined) => Promise<object|null>,
 *   open: (raw: object|undefined, path: string, snapshot?: object|null) => { copied: boolean, snapshotTakenAt: string|null },
 *   toSave: () => object,
 *   savedTo: (path: string) => void,
 *   renamedTo: (path: string) => void,
 *   clear: () => void,
 *   block: () => object|null,
 *   setBlock: (next: object) => void,
 * }}
 *   `snapshotFor` is what `open` needs for a loaded file's `settings`. It can
 *   wait for the disk, so it is awaited before anything of the project is
 *   opened: `open` itself never waits, and a scan that ends or a save made
 *   meanwhile still belongs to the project before.
 *   `open` takes a loaded file's `settings`: a file without one (made before
 *   #1085) takes the one snapshot of Configuration every older project
 *   starts from (decision 6, project_settings_snapshot.js), `copied` then
 *   true and `snapshotTakenAt` its time; with no snapshot (it failed), it
 *   takes Configuration as it is now. It is written with the next save. `toSave` is the block to
 *   write, made from the form for a project saved the first time. `savedTo`
 *   is told the file each save wrote, `renamedTo` the one the project's file
 *   was renamed to: it is the project's name from then on, and the renders
 *   queued from it take that name. Those queued before a copy was saved
 *   elsewhere stay the original's. `clear` is New Session.
 */
export function createProjectSettings({ markDirty: mark }) {
  markDirty = mark;

  const hasSettings = (raw) => !!raw && typeof raw === 'object';
  const snapshotFor = async (raw) => (hasSettings(raw) ? null : snapshotInEffect());

  function open(raw, path, snapshot = null) {
    logFollowed(); // the last project's edits, before this one's lines
    const opened = openBlock(raw, path, snapshot);
    projectKey = path;
    keyIsFile = true;
    projectNumber += 1;
    blockChanged();
    return opened;
  }

  /** Makes `raw` the open block, or for a file without one `snapshot`, the
   *  one older projects start from. Returns what `open` does. */
  function openBlock(raw, path, snapshot) {
    const form = formNow();
    lookAt(form);
    if (hasSettings(raw)) {
      block = raw;
      logDiffering(form, path);
      return { copied: false, snapshotTakenAt: null };
    }
    if (snapshot) {
      block = blockFromSnapshot(snapshot, pcId);
      logFrontendEvent(projectSettingsFromSnapshotLine(path, snapshot));
      logDiffering(form, path);
      return { copied: true, snapshotTakenAt: snapshot.takenAt };
    }
    block = form ? blockFromForm(form, { pcId, madeWith: madeWithOf(form.hl_path) }) : null;
    if (block) logFrontendEvent(projectSettingsCopiedLine(path));
    return { copied: !!block, snapshotTakenAt: null };
  }

  /** Names, in the activity log, the settings the open block sets other
   *  than Configuration's: a capture uses the block's. */
  function logDiffering(form, path) {
    const differs = form ? keysDifferingFromForm(form, block, pcId) : [];
    if (differs.length > 0) logFrontendEvent(projectSettingsDifferLine(path, differs));
  }

  function toSave() {
    if (!block) {
      const form = formNow();
      lookAt(form);
      block = form ? blockFromForm(form, { pcId, madeWith: madeWithOf(form.hl_path) }) : null;
      projectKey = newId();
      keyIsFile = false;
      projectNumber += 1;
      // savedTo sends them under the file's name; the id is for a save that
      // fails or takes long.
      sendProjectFoldersSoon(() => [projectKey, block, pcId]);
    }
    return block || undefined;
  }

  /** The open project is the file `path` now. `isSameProject`: whatever was
   *  queued under its name until now goes with it; false for a copy. */
  function takeName(path, { isSameProject }) {
    if (projectKey === null || samePath(projectKey, path)) return;
    const before = projectKey;
    projectKey = path;
    keyIsFile = true;
    sendProjectFolders(projectKey, block, pcId);
    if (isSameProject) sendProjectRename(before, path);
  }

  /** A project with a file of its own already, saved to another, is a copy. */
  const savedTo = (path) => takeName(path, { isSameProject: !keyIsFile });
  const renamedTo = (path) => takeName(path, { isSameProject: true });

  function clear() {
    logFollowed();
    block = null;
    projectKey = null;
    keyIsFile = false;
    projectNumber += 1;
    formAtLastLook = null;
    blockChanged();
  }

  return {
    snapshotFor,
    open,
    toSave,
    savedTo,
    renamedTo,
    clear,
    block: () => block,
    setBlock: (next) => { block = next; },
  };
}
