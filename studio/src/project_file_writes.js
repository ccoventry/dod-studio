// project_file_writes.js
// What this window did to each project file, for the others that read or write
// it: whose turn it is, and which texts on disk are its own. project_file.js
// saves through here, and project_session.js waits here before it reads.

import { pathKey } from './path_display.js';

/** Tells one text of a project file from another, without holding on to the
 *  text, which can be tens of megabytes: its length and a 32-bit hash. */
export function textMark(text) {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193);
  return `${text.length}:${hash >>> 0}`;
}

const turns = new Map(); // pathKey -> the end of the last save asked for on that file
const asked = new Map(); // pathKey -> how many saves of that file were asked for

/** Runs `work`, a save of `path` or a read and the save that goes back to it, once the saves asked for before it have ended.
 *  Another file's never waits: a drive that stopped answering holds only its
 *  own projects. Resolves or rejects as `work` does. */
export function inFileTurn(path, work) {
  const key = pathKey(path);
  asked.set(key, savesAsked(path) + 1);
  const run = (turns.get(key) ?? Promise.resolve()).then(work);
  const ended = run.catch(() => {}); // the caller gets the rejection; the next one only waits for the end
  turns.set(key, ended);
  ended.then(() => { if (turns.get(key) === ended) turns.delete(key); });
  return run;
}

/** How many saves of `path` this window was asked for, to tell whether one
 *  came in since a read of it began. */
export function savesAsked(path) {
  return asked.get(pathKey(path)) ?? 0;
}

/** Resolves once the saves of `path` asked for so far have ended. */
export async function savesEnded(path) {
  await turns.get(pathKey(path));
}

/** Whether a save of any project file is still being written or waiting for
 *  its turn, one of a project that isn't open any more included. */
export function isSavingProject() {
  return turns.size > 0;
}

const markKey = (path, mark) => `${pathKey(path)}|${mark}`;
const replacedBy = new Map(); // markKey of a text -> the mark this window wrote over it
const keptAt = new Map(); // markKey of a text -> the backup that holds it

/** This window replaced the text `before` at `path` with `after` (marks). */
export function noteOwnWrite(path, before, after) {
  if (before !== after) replacedBy.set(markKey(path, before), after);
}

/** Whether the text `onDisk` at `path` is `known`, or came from it through this
 *  window's own writes alone: a save before this one, or a batch's marks. */
export function isOwnText(path, known, onDisk) {
  const seen = new Set();
  for (let mark = known; mark !== undefined && !seen.has(mark); mark = replacedBy.get(markKey(path, mark))) {
    if (mark === onDisk) return true;
    seen.add(mark);
  }
  return false;
}

/** `backup` holds the text `mark` of `path`. */
export function noteKept(path, mark, backup) {
  keptAt.set(markKey(path, mark), backup);
}

/** The backup this window made of the text `mark` of `path`, or undefined: a
 *  save tried again needs no second one. */
export function keptBackup(path, mark) {
  return keptAt.get(markKey(path, mark));
}
