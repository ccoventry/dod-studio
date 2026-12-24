// moved_queue_rows.js
// Which queue rows follow the demos the Demo Auditor's Consolidate, or its
// Undo, moved (#872). A row can name its demo by another path than the move
// does (a mapped drive or a linked folder against where it really is), so
// both are also compared by their real paths, which the backend resolves.

import { consolidateRealPaths, logFrontendEvent } from './ipc_bridge.js';
import { pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

/**
 * How long the queue waits for the real paths: a queued demo on a network
 * drive that is offline can hold the answer for minutes.
 */
export const REAL_PATHS_WAIT_MS = 5000;

/**
 * The real path of every path the rows and `pairs` name, as a Map. Without
 * them (the backend call failed, logged there, or took longer than
 * REAL_PATHS_WAIT_MS) it is empty, and paths compare as written.
 */
export async function realPathsFor(demos, pairs) {
  const paths = [...new Set([...demos.map((d) => d.path), ...pairs.flatMap(({ from, to }) => [from, to])])];
  let timer;
  const tooLong = new Promise((resolve) => { timer = setTimeout(() => resolve('too long'), REAL_PATHS_WAIT_MS); });
  try {
    const real = await Promise.race([consolidateRealPaths(paths), tooLong]);
    if (real === 'too long') {
      logFrontendEvent(STRINGS.AUDITOR.realPathsSlowLogLine(REAL_PATHS_WAIT_MS / 1000));
      return new Map();
    }
    return new Map(paths.map((p, i) => [p, real?.[i] ?? p]));
  } catch {
    return new Map();
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Calls `relocate(demo, to)` for each queued row whose file a pair moved, in
 * the pairs' order, and returns what it returned. A row on a recycled copy
 * stays as it is when another row has the demo kept in its place: two rows on
 * one file would share its take records.
 */
export function followMovedRows(demos, pairs, realPaths, relocate) {
  const keysOf = (path) => [pathKey(path), pathKey(realPaths.get(path) ?? path)];
  const rows = new Map();
  const put = (path, demo) => keysOf(path).forEach((key) => rows.set(key, demo));
  const rowAt = (path) => keysOf(path).map((key) => rows.get(key)).find(Boolean);
  demos.forEach((demo) => put(demo.path, demo));
  const moves = [];
  for (const { from, to } of pairs) {
    const demo = rowAt(from);
    const other = rowAt(to);
    if (!demo || (other && other !== demo)) continue;
    [...keysOf(demo.path), ...keysOf(from)].forEach((key) => rows.delete(key));
    moves.push(relocate(demo, to));
    put(to, demo);
  }
  return moves;
}
