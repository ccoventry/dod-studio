// split_status.js
// Whether a demo that recorded more than one map was already split next to
// it (native::demo_split_status), for the queue row's hint and the Demo
// Analyzer's notice: once every map a split would write has its file there,
// they stop suggesting a split.
//
// Asked when shown, never stored with the scan: a split can happen after the
// scan and its pieces can be deleted again, so an answer is kept only a few
// seconds, enough to spare the backend while the queue redraws.
//
// The backend looks for pieces named after the demo or after its first
// repair name (`<name>_repaired.dem`). A kept Repair & Split (#1735) whose
// repair took another name (`_repaired-2.dem`, an older `_repaired.dem`
// being there) split that copy, so its pieces are remembered (queue_repair.js)
// and answered first while they are all there.

import { demoSplitStatus, filesExist } from './ipc_bridge.js';
import { createCachedCheck } from './cached_check.js';
import { fileNameOf, samePath } from './path_display.js';
import { SHORT_MAP_SECONDS } from './split_pane.js';

/** How long an answer is reused before the folder is looked at again. */
export const RECHECK_AFTER_MS = 3000;

/**
 * @param {object} deps
 *   ask(path, maps) resolves native's `{ split, files }`;
 *   exist(paths) resolves one boolean per path (ipc_bridge's filesExist), or
 *   null when it could not tell, for the remembered pieces;
 *   now() the clock in ms (tests pass their own).
 * @returns {{ last(path): object|null, check(path, maps): Promise<object|null>, rememberPieces(path, pieces): void }}
 *   `last` is the answer already known for `path`, or null; `check` resolves
 *   a fresh one (or the last, while it is under RECHECK_AFTER_MS old), and
 *   null when the backend could not tell: the caller then keeps suggesting
 *   a split, which is harmless. Two checks of one demo at once share a call.
 *   `rememberPieces(path, pieces)`: the full paths of the pieces a kept
 *   Repair & Split of `path` wrote; `check` answers them, split, while every
 *   one is there next to `path`, before asking the backend. One remembered while a check
 *   is under way is not lost to that check's older answer: it asks again.
 */
export function createSplitStatusCheck({ ask, exist = null, now = () => Date.now() }) {
  const kept = new Map(); // demo path -> the pieces its kept Repair & Split wrote
  // A row pointed at another file while its Repair & Split ran (Locate…, an
  // identical copy) has its pieces in the old folder, where Add its maps
  // doesn't look (queue_split.js piecesNextTo): native answers for it.
  const nextTo = (path, pieces) => pieces.every((p) => samePath(pathNextTo(path, fileNameOf(p)), p));
  const keptAnswer = async (path, pieces) => {
    if (!pieces || !exist || !nextTo(path, pieces)) return null;
    const found = await exist(pieces);
    const all = Array.isArray(found) && found.length === pieces.length && found.every((f) => f === true);
    return all ? { split: true, files: pieces.map((p) => fileNameOf(p)) } : null;
  };
  const answer = async (path, maps) => {
    const pieces = kept.get(path);
    const remembered = await keptAnswer(path, pieces);
    const result = remembered ?? (await ask(path, maps));
    // Pieces remembered meanwhile are newer than what this check read.
    return kept.get(path) === pieces ? result : answer(path, maps);
  };
  const cached = createCachedCheck({ ask: answer, keepMs: RECHECK_AFTER_MS, now });
  return {
    last: cached.last,
    check: cached.check,
    rememberPieces(path, pieces) {
      if (!pieces?.length) return;
      kept.set(path, [...pieces]);
      if (nextTo(path, pieces)) cached.remember(path, { split: true, files: pieces.map((p) => fileNameOf(p)) });
    },
  };
}

/** Studio's one checker, over IPC, with the auto split's shortest map. */
export const splitStatus = createSplitStatusCheck({
  ask: (path, maps) => demoSplitStatus(path, maps, SHORT_MAP_SECONDS),
  exist: (paths) => filesExist(paths),
});

/** Whether `status` (native's answer, or null when unknown) says split. */
export function isAlreadySplit(status) {
  return status?.split === true;
}

/** The full path of `name`, a file next to the demo at `demoPath`, with the
 *  demo's own separator. */
export function pathNextTo(demoPath, name) {
  const path = String(demoPath || '');
  return path.slice(0, path.length - fileNameOf(path).length) + name;
}

/**
 * The pieces `files` (an answer's file names, split next to the demo at
 * `demoPath`) as a split's Written list, `[{ path, index }]`: `index` the
 * map's place in the demo from Split Maps' `_split<N>_` name, which tells
 * split_carry.js which piece holds the first map's highlights. It is read
 * right after the demo's own stem (or its repair's, `<stem>_repaired`), so a
 * demo whose own name holds `_split1_` is not misread; a name that does not
 * start with the stem goes by its last `_split<N>_`. A piece named the way
 * splits did before `_split<N>` has no index, and split_carry.js then goes
 * by the map's name. Pure.
 */
export function piecesNextTo(demoPath, files) {
  const stem = fileNameOf(String(demoPath || '')).replace(/\.[^.]*$/, '');
  const afterStem = new RegExp(`^${escapeRegExp(stem)}(?:_repaired)?_split(\\d+)_[^\\\\/]*\\.dem$`, 'i');
  return (files || []).map((name) => {
    const n = afterStem.exec(name) ?? /^.*_split(\d+)_[^\\/]*\.dem$/i.exec(name);
    return { path: pathNextTo(demoPath, name), index: n ? Number(n[1]) - 1 : undefined };
  });
}

function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}
