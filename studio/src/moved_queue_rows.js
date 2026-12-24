// moved_queue_rows.js
// Which queue rows follow the demos the Demo Auditor's Consolidate, or its
// Undo, moved (#872). A row can name its demo by another path than the move
// does (a mapped drive or a linked folder against where it really is), so
// both are also compared by their real paths, which the backend resolves.

import { consolidateRealPaths } from './ipc_bridge.js';
import { pathKey } from './path_display.js';

/**
 * The real path of every path the rows and `pairs` name, as a Map. Without
 * one (the backend call failed, logged there) paths compare as written.
 */
export async function realPathsFor(demos, pairs) {
  const paths = [...new Set([...demos.map((d) => d.path), ...pairs.flatMap(({ from, to }) => [from, to])])];
  try {
    const real = await consolidateRealPaths(paths);
    return new Map(paths.map((p, i) => [p, real?.[i] ?? p]));
  } catch {
    return new Map();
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
