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

import { filesExist, logFrontendEvent } from './ipc_bridge.js';
import { fileNameOf, namesApart, pathKey, samePath } from './path_display.js';
import { splitStatus } from './split_status.js';
import { STRINGS } from './strings.js';

/** The swaps under way, each `{ added, rowOf }`: the paths its scan put in as
 *  new rows, and the row that stands for a path (standingRows). Two demos can
 *  hold the same map, so one swap's new row can be the identical copy that
 *  stands in for another's (#2444). */
const underWay = new Set();

/** Why a queued identical copy can't stand for a new demo's file: its row left
 *  the queue, its own file is missing, or it is the original itself, which
 *  never stands for its own new demo. */
export const COPY_UNUSED = Object.freeze({ LEFT: 'left', FILE_MISSING: 'file-missing', ORIGINAL: 'original' });

/**
 * Scans `paths`, the demos written from `original`, into the queue and puts
 * them in its place. `app`: `getDemos()` the queue, `removeDemo(demo)` take
 * one row out of it, `scan(paths, opts)` queue_scan.js's scanFor, resolving
 * its whole result (`opts` is passed on, with `onAdded` and `besides`).
 *
 * The swap is done only when the scan ended (not cancelled, not failed) and
 * every one of `paths` has a row in the queue afterwards: its own, or the
 * queued demo the scan left it out as an identical copy of, which then stands
 * for it, at the piece's path or its own as the switch question was answered
 * (#2444). Not one whose own file is missing, though: the work would sit on a
 * row that can't play, beside a file that can. A file deleted since it was
 * written is skipped by the scan, and the original then stays rather than lose
 * its work to the pieces that are left (#1735). Then `original`'s row comes
 * out: the row itself, or the one at its path when another scan rescanned it
 * into a new object while this one waited.
 *
 * Otherwise the original stays, and the demos this scan added come out
 * again (one that was in the queue before, or that another scan added
 * meanwhile, is left in). `app.onMissing(files, copies, unread)`, when given, hears
 * what a finished scan left out, for the caller's toast: the names of the files
 * that are gone, and apart from them the files left out as identical copies of
 * a row that can't stand for them, `[{ file, row, why }]` (`why` a
 * COPY_UNUSED), and the names of those there but not added, as one the scan
 * couldn't read.
 *
 * `opts.beforeGrouping(rows)`, when given, runs in the scan's turn (as
 * runScan's) only when the swap would go ahead then: not after a Cancel
 * Scan, and not while one of `paths` is missing. A kept original then keeps
 * its demo group place (#2256). What it returns, when a function, is called
 * if the original is kept after all, to give that place back. Every one of
 * `paths` is in the queue when it runs, in it already or just added; a scan
 * with nothing new never calls runScan's, so it then runs just before the
 * original's row comes out.
 *
 * `opts.beforeSwap(look)`, when given, runs once the scan ended and every one
 * of `paths` is in, with the original's row still queued: a question it asks
 * loses nothing to a save or a close meanwhile. `look()` is the swap as the
 * queue is now, `{ original, queued, rows }` (as resolved, below), or null
 * when one of its rows is gone. It answers with a promise while it has
 * something to ask, and at once when it hasn't; false keeps the original as
 * above. After a promise it is run again, as the rows can have changed until
 * then (another swap can share one), so the swap always follows an answer
 * given at once, with nothing in between.
 *
 * Resolves null when the original was kept, else `{ from, queued, rows }`:
 * `from` the original's row that came out, which is the one to carry the work
 * from, or null when its row had already left the queue (nothing is carried
 * then: its work went with it); `rows` the queue's row for each of `paths`, in
 * their order; `queued` the paths of those rows this scan did not put in: they
 * were in the queue already and may hold work of their own, which the carry
 * keeps (split_carry.js's keepQueuedPieceWork). `app.onSwapped(result)`, when
 * given, hears it in the same step as the row comes out, for the carry: a swap
 * that ends at the same moment must find that work on a row they share.
 * A scan that throws takes out what it added too, and rejects.
 */
export async function swapInScanned(app, original, paths, opts = {}) {
  const { getDemos, removeDemo, scan } = app;
  const name = fileNameOf(original.path);
  // `paths` were just written next to it, so an answer from before the job
  // ("not split") no longer holds: the redraw the scan ends with asks again,
  // and a kept row offers Add its maps at once (#1735). Nobody is told: a
  // line drawn anew now would leave the job that shows its progress there. A
  // file found gone is told, below: Highlight Details may say it is there.
  splitStatus.drop(original.path);
  const rowNow = () => getDemos().find((d) => d === original)
    ?? getDemos().find((d) => samePath(d.path, original.path))
    ?? null;
  const { rowOf, usableRowOf, holdCopies } = standingRows(getDemos, rowNow);
  // `added`: told once they are in, so a scan that throws afterwards still
  // has them taken back.
  const mine = { added: [], rowOf };
  const rows = () => paths.map(rowOf);
  const allIn = () => rows().every(Boolean);
  const addedRows = () => mine.added.map(rowOf).filter(Boolean);
  const queuedBefore = () => {
    const own = addedRows();
    return [...new Set(rows())].filter((r) => r && !own.includes(r)).map((r) => r.path);
  };
  const look = () => {
    const row = rowNow();
    return row && paths.every(usableRowOf) ? { original: row, queued: queuedBefore(), rows: rows() } : null;
  };
  let giveBack = null;
  let placed = false;
  const takeBack = () => {
    giveBack?.();
    addedRows().forEach((d) => removeDemo(d));
  };
  const beforeGrouping = opts.beforeGrouping && ((_demos, scanState) => {
    holdCopies(scanState?.copies);
    if (scanState?.cancelled || paths.length === 0 || !allIn()) return;
    placed = true;
    const undo = opts.beforeGrouping(rows());
    if (typeof undo === 'function') giveBack = undo;
  });
  const onAdded = (added) => {
    mine.added = added;
    addedRows(); // holds them, wherever their files are pointed from here on
  };
  underWay.add(mine);
  try {
    let result;
    let finished;
    try {
      const { beforeSwap, ...scanOpts } = opts;
      result = await scan(paths, { ...scanOpts, beforeGrouping, besides: original, onAdded });
      holdCopies(result?.copies);
      finished = Boolean(result?.ok && !result.cancelled && paths.length > 0);
      while (finished && beforeSwap && look()) {
        const goAhead = beforeSwap(look);
        const asked = typeof goAhead?.then === 'function';
        finished = asked ? await goAhead : goAhead;
        if (!asked) break;
      }
    } catch (err) {
      takeBack();
      throw err;
    }
    if (!finished) {
      takeBack();
      if (!result?.ok) {
        splitStatus.forget(original.path);
        // A scan of files that are all gone fails as a whole, so none was missed one by one.
        const gone = await goneFrom(paths, original);
        if (gone.length > 0) {
          logFrontendEvent(STRINGS.MAIN.queueSwapMissingLog(name, gone));
          app.onMissing?.(gone, []);
        }
      }
      return null;
    }
    const missing = paths.filter((p) => !usableRowOf(p));
    if (missing.length > 0) {
      const { left, copies } = splitByCopy(missing, [...(result.copies ?? []), ...(result.copiesGone ?? [])], { original, rowOf });
      takeBack();
      const files = left.length > 0 ? await goneFrom(left, original) : [];
      const unread = left.map(fileNameOf).filter((file) => !files.includes(file));
      // A piece the scan couldn't read may be cut short, and is then split again.
      if (left.length > 0) splitStatus.forget(original.path);
      if (files.length > 0) logFrontendEvent(STRINGS.MAIN.queueSwapMissingLog(name, files));
      if (unread.length > 0) logFrontendEvent(STRINGS.MAIN.queueSwapUnreadLog(name, unread));
      if (copies.length > 0) logFrontendEvent(STRINGS.MAIN.queueSwapCopyLog(name, copies));
      app.onMissing?.(files, copies, unread);
      return null;
    }
    if (!placed) opts.beforeGrouping?.(rows());
    const from = rowNow();
    const done = { from, queued: queuedBefore(), rows: rows() };
    logStandIns(name, paths, done.rows);
    leaveToThisSwap(mine, done.rows);
    if (from) removeDemo(from);
    else logFrontendEvent(STRINGS.MAIN.queueSwapRowGoneLog(name));
    app.onSwapped?.(done);
    return done;
  } finally {
    underWay.delete(mine);
  }
}

/** The names of `paths`' files that aren't there any more; none when that
 *  can't be told, as when `original`'s file isn't there either: the drive may
 *  only be away. */
async function goneFrom(paths, original) {
  const [originalThere, ...there] = await filesExist([original.path, ...paths]) ?? [];
  return originalThere ? paths.filter((_, i) => !there[i]).map(fileNameOf) : [];
}

/** `opts.beforeGrouping`'s step for a demo in a demo group (#2081, #2263): the
 *  queued demo `stand` takes `demo`'s place in it with `replaceInGroup`
 *  (demo_groups.js's replacePart), whether the scan just added it or it was in
 *  the queue already. Returns the undo swapInScanned runs when the swap doesn't
 *  go ahead after all, or null when no place was taken: a copy queued before
 *  can have one of its own. */
export function takeGroupPlace(replaceInGroup, demo, stand) {
  if (!stand || replaceInGroup(demo, stand) === false) return null;
  return () => replaceInGroup(stand, demo);
}

/**
 * Which row of the queue stands for each new demo's file: the one at its path,
 * or the identical copy the scan left it out for (`holdCopies`, scanFor's
 * `copies`). Rows are held, not their paths: the copies question can point one
 * at another file, and a rescan puts a new one at its path. Never the
 * original's (`originalNow()`), whose place the new demos take. `usableRowOf`
 * leaves out a copy whose own file is missing.
 */
function standingRows(getDemos, originalNow) {
  const held = new Map();
  const stillQueued = (row) => row && (getDemos().find((d) => d === row) ?? getDemos().find((d) => samePath(d.path, row.path)));
  const rowOf = (path) => {
    const key = pathKey(path);
    const row = getDemos().find((d) => samePath(d.path, path)) ?? stillQueued(held.get(key));
    if (!row || row === originalNow()) return null;
    held.set(key, row);
    return row;
  };
  return {
    rowOf,
    usableRowOf(path) {
      const row = rowOf(path);
      return row?.missing && !samePath(row.path, path) ? null : row;
    },
    holdCopies(copies = []) {
      copies.forEach(({ demo, sameAs }) => {
        const key = pathKey(demo.path);
        if (!held.has(key)) held.set(key, sameAs);
      });
    },
  };
}

/** `rows` now stand for a demo whose row is leaving, with its work: another
 *  swap under way that had added one no longer takes it back out, and counts
 *  it as in the queue already, whose work its own carry keeps. */
function leaveToThisSwap(mine, rows) {
  underWay.forEach((other) => {
    if (other !== mine) other.added = other.added.filter((p) => !rows.includes(other.rowOf(p)));
  });
}

/** Says which queued rows stand for a new demo they are identical copies of,
 *  each at its own path still. */
function logStandIns(name, paths, rows) {
  const copies = paths.map((path, i) => [path, rows[i].path])
    .filter(([path, at]) => !samePath(path, at))
    .map((pair) => namesApart(pair))
    .map(([file, row]) => ({ file, row }));
  if (copies.length > 0) logFrontendEvent(STRINGS.MAIN.queueSwapStandInLog(name, copies));
}

/** The `missing` paths as `{ left, copies }`: a path among `scanCopies` is
 *  there on disk, and was left out as an identical copy of a row that can't
 *  stand for it (onMissing's `copies`); `left` are the other paths. */
function splitByCopy(missing, scanCopies, { original, rowOf }) {
  const left = [];
  const copies = [];
  missing.forEach((path) => {
    const copy = scanCopies.find((c) => samePath(c.demo.path, path));
    if (!copy) {
      left.push(path);
      return;
    }
    const why = samePath(copy.sameAs.path, original.path) ? COPY_UNUSED.ORIGINAL : rowOf(path) ? COPY_UNUSED.FILE_MISSING : COPY_UNUSED.LEFT;
    const [file, row] = namesApart([path, copy.sameAs.path]);
    copies.push({ file, row, why });
  });
  return { left, copies };
}
