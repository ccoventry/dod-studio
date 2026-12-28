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

import { logFrontendEvent } from './ipc_bridge.js';
import { fileNameOf, samePath } from './path_display.js';
import { splitStatus } from './split_status.js';
import { STRINGS } from './strings.js';

/**
 * Scans `paths`, the demos written from `original`, into the queue and puts
 * them in its place. `app`: `getDemos()` the queue, `removeDemo(demo)` take
 * one row out of it, `scan(paths, opts)` queue_scan.js's scanFor, resolving
 * its whole result (`opts` is passed on, with `onAdded` and `inPlaceOf`).
 *
 * The swap is done only when the scan ended (not cancelled, not failed) and
 * every one of `paths` is in the queue afterwards: a file deleted since it
 * was written is skipped by the scan, and the original then stays rather
 * than lose its work to the pieces that are left (#1735). Then `original`'s
 * row comes out: the row itself, or the one at its path when another scan
 * rescanned it into a new object while this one waited.
 *
 * Otherwise the original stays, and the demos this scan added come out
 * again (one that was in the queue before, or that another scan added
 * meanwhile, is left in). `app.onMissing(files, copies)`, when given, hears
 * what a finished scan left out, for the caller's toast: the file names, and
 * apart from them the files that are identical copies of another queued row
 * (#21), `[{ file, row }]`, whose switch to that file was answered No.
 *
 * `opts.beforeGrouping()`, when given, runs in the scan's turn (as
 * runScan's) only when the swap would go ahead then: not after a Cancel
 * Scan, and not while one of `paths` is missing. A kept original then keeps
 * its demo group place (#2256). What it returns, when a function, is called
 * if the original is kept after all, to give that place back. Every one of
 * `paths` is in the queue when it runs, in it already or just added; a scan
 * with nothing new never calls runScan's, so it then runs just before the
 * original's row comes out.
 *
 * `opts.beforeSwap(row, queued)`, when given, is awaited once the scan ended
 * and every one of `paths` is in, with the original's row still queued: a
 * question it asks loses nothing to a save or a close meanwhile. Resolving
 * false keeps the original as above. `queued` is as in the result.
 *
 * Resolves null when the original was kept, else `{ from, queued }`: `from`
 * the original's row that came out, which is the one to carry the work
 * from, or null when its row had already left the queue (nothing is carried
 * then: its work went with it); `queued` those of `paths` this scan did not
 * put in as new rows: they were in the queue already and may hold work of
 * their own, which the carry keeps (split_carry.js's keepQueuedPieceWork).
 * A scan that throws takes out what it added too, and rejects.
 */
export async function swapInScanned(app, original, paths, opts = {}) {
  const { getDemos, removeDemo, scan } = app;
  const name = fileNameOf(original.path);
  // `paths` were just written next to it, so an answer from before the job
  // ("not split") no longer holds: the redraw the scan ends with asks again,
  // and a kept row offers Add its maps at once (#1735).
  splitStatus.forget(original.path);
  // The paths this scan added, as runScan reports them: told once they are
  // in, so a scan that throws afterwards still has them taken back.
  let added = [];
  const allIn = () => paths.every((p) => getDemos().some((d) => samePath(d.path, p)));
  let giveBack = null;
  let placed = false;
  const takeBack = () => {
    giveBack?.();
    getDemos()
      .filter((d) => added.some((p) => samePath(d.path, p)))
      .forEach((d) => removeDemo(d));
  };
  const beforeGrouping = opts.beforeGrouping && ((_demos, scanState) => {
    if (scanState?.cancelled || paths.length === 0 || !allIn()) return;
    placed = true;
    const undo = opts.beforeGrouping();
    if (typeof undo === 'function') giveBack = undo;
  });
  const rowNow = () => getDemos().find((d) => d === original)
    ?? getDemos().find((d) => samePath(d.path, original.path))
    ?? null;
  const queuedBefore = () => paths.filter((p) => !added.some((a) => samePath(a, p)));
  let result;
  let finished;
  try {
    const { beforeSwap, ...scanOpts } = opts;
    result = await scan(paths, { ...scanOpts, beforeGrouping, inPlaceOf: original, onAdded: (p) => { added = p; } });
    if (Array.isArray(result?.added)) added = result.added;
    finished = Boolean(result?.ok && !result.cancelled && paths.length > 0);
    if (finished && beforeSwap && allIn() && rowNow()) finished = await beforeSwap(rowNow(), queuedBefore());
  } catch (err) {
    takeBack();
    throw err;
  }
  if (finished) {
    const missing = paths.filter((p) => !getDemos().some((d) => samePath(d.path, p)));
    if (missing.length === 0) {
      if (!placed) opts.beforeGrouping?.();
      const row = rowNow();
      if (row) removeDemo(row);
      else logFrontendEvent(STRINGS.MAIN.queueSwapRowGoneLog(name));
      return { from: row, queued: queuedBefore() };
    }
    const { files, copies } = splitByCopy(missing, result.copies);
    if (files.length > 0) logFrontendEvent(STRINGS.MAIN.queueSwapMissingLog(name, files));
    if (copies.length > 0) logFrontendEvent(STRINGS.MAIN.queueSwapCopyLog(name, copies));
    app.onMissing?.(files, copies);
  }
  takeBack();
  return null;
}

/** The `missing` paths as onMissing's `{ files, copies }`: a path among the
 *  scan's `scanCopies` (scanFor's `copies`) is there on disk, and was left out
 *  as an identical copy of a row in the queue. */
function splitByCopy(missing, scanCopies = []) {
  const files = [];
  const copies = [];
  missing.forEach((path) => {
    const copy = scanCopies.find((c) => samePath(c.demo.path, path));
    if (copy) copies.push({ file: fileNameOf(path), row: copy.sameAs.name || fileNameOf(copy.sameAs.path) });
    else files.push(fileNameOf(path));
  });
  return { files, copies };
}
