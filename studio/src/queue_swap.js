// queue_swap.js
// A Split's or Repair's new demos taking the original demo's row in the
// Master Demo Queue (#1735). The original's row stays until the scan of the
// new demos has ended: scans run one after another (queue_scan.js), so that
// scan can wait behind others, and a project saved meanwhile keeps the row
// and its work. When Cancel Scan stops that scan, or it fails, the original
// stays and the new demos it had put in come out again, so the queue holds
// the original or its new demos, never both and never neither. The files
// stay on disk either way.

import { samePath } from './path_display.js';

/**
 * Scans `paths`, the demos written from `original`, into the queue and puts
 * them in its place. `app`: `getDemos()` the queue, `removeDemo(demo)` take
 * one row out of it, `scan(paths, opts)` queue_scan.js's scanFor, resolving
 * its whole result (`opts` is passed on). Once the scan ends, `original`'s
 * row comes out. When the scan was cancelled or failed, it stays, and the
 * demos of `paths` the scan added come out again (one that was in the queue
 * before the scan is left in). Resolves true when the new demos took the
 * original's place, false when the original was kept. A scan that throws
 * leaves the queue as the scan left it, the original included, and rejects.
 */
export async function swapInScanned(app, original, paths, opts) {
  const { getDemos, removeDemo, scan } = app;
  const isNew = (d) => paths.some((p) => samePath(d.path, p));
  const queuedBefore = getDemos().filter(isNew).map((d) => d.path);
  const result = await scan(paths, opts);
  if (result?.ok && !result.cancelled) {
    removeDemo(original);
    return true;
  }
  getDemos()
    .filter((d) => isNew(d) && !queuedBefore.some((p) => samePath(d.path, p)))
    .forEach((d) => removeDemo(d));
  return false;
}
