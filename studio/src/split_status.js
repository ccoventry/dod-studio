// split_status.js
// Whether a demo that recorded more than one map was already split next to
// it (native::demo_split_status), for the queue row's hint and the Demo
// Analyzer's notice: once every map a split would write has its file there,
// they stop suggesting a split.
//
// Asked when shown, never stored with the scan: a split can happen after the
// scan and its pieces can be deleted again, so an answer is kept only a few
// seconds, enough to spare the backend while the queue redraws.

import { demoSplitStatus } from './ipc_bridge.js';
import { createCachedCheck } from './cached_check.js';
import { fileNameOf } from './path_display.js';
import { SHORT_MAP_SECONDS } from './split_pane.js';

/** How long an answer is reused before the folder is looked at again. */
export const RECHECK_AFTER_MS = 3000;

/**
 * @param {object} deps
 *   ask(path, maps) resolves native's `{ split, files }`;
 *   now() the clock in ms (tests pass their own).
 * @returns {{ last(path): object|null, check(path, maps): Promise<object|null>, drop(path): void, forget(path): void, onForgotten(listener): void }}
 *   `last` is the answer already known for `path`, or null; `check` resolves
 *   a fresh one (or the last, while it is under RECHECK_AFTER_MS old), and
 *   null when the backend could not tell: the caller then keeps suggesting
 *   a split, which is harmless. Two checks of one demo at once share a call.
 *   `forget`, once a split ended, drops an answer from before it, and
 *   `onForgotten` calls `listener(path)` then; `drop` tells nobody
 *   (cached_check.js).
 */
export function createSplitStatusCheck({ ask, now = () => Date.now() }) {
  return createCachedCheck({ ask, keepMs: RECHECK_AFTER_MS, now });
}

/** Studio's one checker, over IPC, with the auto split's shortest map. */
export const splitStatus = createSplitStatusCheck({
  ask: (path, maps) => demoSplitStatus(path, maps, SHORT_MAP_SECONDS),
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
 * right after the demo's own stem (or a repair's, `<stem>_repaired`,
 * `<stem>_repaired-2`), so a demo whose own name holds `_split1_` is not
 * misread; a name that does not start with the stem goes by its last
 * `_split<N>_`. A piece named the way splits did before `_split<N>` has no
 * index, and split_carry.js then goes by the map's name. Pure.
 */
export function piecesNextTo(demoPath, files) {
  const stem = fileNameOf(String(demoPath || '')).replace(/\.[^.]*$/, '');
  const afterStem = new RegExp(`^${escapeRegExp(stem)}(?:_repaired(?:-\\d+)?)?_split(\\d+)_[^\\\\/]*\\.dem$`, 'i');
  return (files || []).map((name) => {
    const n = afterStem.exec(name) ?? /^.*_split(\d+)_[^\\/]*\.dem$/i.exec(name);
    return { path: pathNextTo(demoPath, name), index: n ? Number(n[1]) - 1 : undefined };
  });
}

function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}
