// queue_swap.js
// A Split's or Repair's new demos taking the original demo's row in the
// Master Demo Queue (#1735). The original's row stays until the scan of the
// new demos has ended: scans run one after another (queue_scan.js), so that
// scan can wait behind others, and a project saved meanwhile keeps the row
// and its work. When Cancel Scan stops that scan, or it fails, the original
// stays and the new demos it had put in come out again, so the queue holds
// the original or its new demos, never both and never neither. The files
// stay on disk either way, and the row's Add its maps or Add its repair
// later puts them in the same way, without writing them again
// (queue_split.js, queue_repair.js).

import { samePath } from './path_display.js';

/**
 * Scans `paths`, the demos written from `original`, into the queue and puts
 * them in its place. `app`: `getDemos()` the queue, `removeDemo(demo)` take
 * one row out of it, `scan(paths, opts)` queue_scan.js's scanFor, resolving
 * its whole result (`opts` is passed on, with `onAdded`). Once the scan
 * ends, `original`'s row comes out: the row itself, or the one at its path
 * when another scan rescanned it into a new object while this one waited.
 * When the scan was cancelled or failed, it stays, and the demos this scan
 * added come out again (one that was in the queue before, or that another
 * scan added meanwhile, is left in). Resolves to the original's row that
 * came out, which is the one to carry the work from, or null when the
 * original was kept. A scan that throws takes out what it added too, and
 * rejects.
 */
export async function swapInScanned(app, original, paths, opts = {}) {
  const { getDemos, removeDemo, scan } = app;
  // The paths this scan added, as runScan reports them: told once they are
  // in, so a scan that throws afterwards still has them taken back.
  let added = [];
  const takeBack = () => getDemos()
    .filter((d) => added.some((p) => samePath(d.path, p)))
    .forEach((d) => removeDemo(d));
  let result;
  try {
    result = await scan(paths, { ...opts, onAdded: (p) => { added = p; } });
  } catch (err) {
    takeBack();
    throw err;
  }
  if (result?.ok && !result.cancelled) {
    const row = getDemos().find((d) => d === original)
      ?? getDemos().find((d) => samePath(d.path, original.path))
      ?? original;
    removeDemo(row);
    return row;
  }
  if (Array.isArray(result?.added)) added = result.added;
  takeBack();
  return null;
}
