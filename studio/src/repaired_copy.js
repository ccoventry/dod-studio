// repaired_copy.js
// Whether a repair was already saved next to a queued damaged demo, under
// the first name a repair takes (`<name>_repaired.dem`,
// hl_demo_auditor::repair::repaired_path). When Cancel Scan stops the scan
// of a repair from the queue, the original's row stays and the repair stays
// on disk (queue_swap.js, #1735); the row then offers Add its repair, which
// puts that file in the row's place, rather than Repair alone, which would
// write a second `_repaired-2.dem`.
//
// A kept repair that wrote another name (`_repaired-2.dem`, an older
// `_repaired.dem` being there) is remembered, and that file offered first,
// also over a check already under way when it was remembered.
//
// Asked when shown, as split_status.js is: the file can be made or deleted
// after the scan, so an answer is kept only a few seconds.

import { filesExist } from './ipc_bridge.js';
import { createCachedCheck } from './cached_check.js';
import { pathNextTo } from './split_status.js';
import { fileNameOf } from './path_display.js';

/** How long an answer is reused before the folder is looked at again. */
export const RECHECK_AFTER_MS = 3000;

/** Where a repair of the demo at `path` is saved first: `<stem>_repaired.dem`
 *  next to it. Pure. */
export function repairedCopyPath(path) {
  const stem = fileNameOf(path).replace(/\.[^.]*$/, '');
  return pathNextTo(path, `${stem}_repaired.dem`);
}

/**
 * @param {object} deps
 *   exist(paths) resolves one boolean per path (ipc_bridge's filesExist),
 *   or null when it could not tell; now() the clock in ms (tests).
 * @returns {{ last(path): string|null, check(path): Promise<string|null>, remember(path, copy): void }}
 *   `last` and `check`: the repaired copy's path when it is there, else null
 *   (also while unknown, so the row offers nothing more by default).
 *   `remember(path, copy)`: the copy a kept repair of `path` wrote
 *   (queue_repair.js, `result.written`). A repair takes the next free name
 *   (`_repaired-2.dem` when an older `_repaired.dem` is there), so the
 *   check offers that file first while it is there, then the first name.
 */
export function createRepairedCopyCheck({ exist, now = () => Date.now() }) {
  const kept = new Map(); // demo path -> the copy its kept repair wrote
  const cached = createCachedCheck({
    keepMs: RECHECK_AFTER_MS,
    now,
    ask: async function answer(path) {
      const first = repairedCopyPath(path);
      const wrote = kept.get(path);
      const copies = wrote && wrote !== first ? [wrote, first] : [first];
      const found = await exist(copies);
      // A copy remembered meanwhile is newer than what this check read.
      if (kept.get(path) !== wrote) return answer(path);
      if (!Array.isArray(found)) return null;
      return copies.find((_, i) => found[i] === true) ?? null;
    },
  });
  return {
    last: cached.last,
    check: cached.check,
    remember(path, copy) {
      if (!copy) return;
      kept.set(path, copy);
      cached.remember(path, copy);
    },
  };
}

/** Studio's one checker, over IPC. */
export const repairedCopyStatus = createRepairedCopyCheck({ exist: (paths) => filesExist(paths) });
