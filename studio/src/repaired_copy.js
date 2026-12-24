// repaired_copy.js
// Whether a repair was already saved next to a queued damaged demo, under
// the first name a repair takes (`<name>_repaired.dem`,
// hl_demo_auditor::repair::repaired_path). When Cancel Scan stops the scan
// of a repair from the queue, the original's row stays and the repair stays
// on disk (queue_swap.js, #1735); the row then offers Add its repair, which
// puts that file in the row's place, rather than Repair alone, which would
// write a second `_repaired-2.dem`.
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
 * @returns {{ last(path): string|null, check(path): Promise<string|null> }}
 *   the repaired copy's path when it is there, else null (also while
 *   unknown, so the row offers nothing more by default).
 */
export function createRepairedCopyCheck({ exist, now = () => Date.now() }) {
  return createCachedCheck({
    keepMs: RECHECK_AFTER_MS,
    now,
    ask: async (path) => {
      const copy = repairedCopyPath(path);
      const found = await exist([copy]);
      return Array.isArray(found) && found[0] === true ? copy : null;
    },
  });
}

/** Studio's one checker, over IPC. */
export const repairedCopyStatus = createRepairedCopyCheck({ exist: (paths) => filesExist(paths) });
