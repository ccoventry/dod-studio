// covered_demos.js
// Which demos in a project are copies that needn't be there (#1963): every
// highlight they have is also in another copy of the same recording that
// stays (same_highlight.js says what the same highlight is). A byte-identical
// copy never gets this far (demo_copies.js); these are a Split Maps piece
// beside its original, a cut-short copy, a re-saved one.
//
// Decided per demo, not per highlight: worst copy first, a demo leaves when
// the demos still staying hold all its highlights. So copies that cover each
// other never all leave, and neither does a chain (A covers B, B covers C):
// every demo that leaves is checked against the ones that stay at the end.
//
// Which copy is worst: one that isn't a Split Maps piece of another here, then one
// that doesn't play, then the shorter (lengths within 1% are equal), then one
// being added over one already in the project, the newer file, the path. The
// owner's work doesn't count: it moves to the copy that stays
// (covered_demo_work.js).
//
// Who takes part: only a demo scanned by this version of highlight detection
// (an older scan can list its highlights differently). A demo whose file is
// gone holds nothing, and a damaged demo or one with no camera data never
// stands in for one without that fault.
//
// Pure: nothing here touches the page, the disk or the queue.

import { bestFirst, fileStem, first, heldByCopies, isSplitPieceOf, splitPieceStems } from './same_highlight.js';
import { scanIsCurrent } from './scan_version.js';

/** Each highlight (the streak object) -> the copies holding it, `[{ demo, streak, at }]`. */
function holdersByHighlight(demos) {
  const holders = new Map();
  heldByCopies(demos).forEach(({ inner, outer, at }) => {
    if (!holders.has(inner.streak)) holders.set(inner.streak, []);
    holders.get(inner.streak).push({ demo: outer.demo, streak: outer.streak, at });
  });
  return holders;
}

/** The demos joined by a shared highlight, as lists: the copies of one recording. */
function copySets(demos, holders) {
  const linked = new Map();
  const link = (a, b) => {
    if (!linked.has(a)) linked.set(a, new Set());
    linked.get(a).add(b);
  };
  demos.forEach((demo) => (demo.streaks || []).forEach((s) => (holders.get(s) || []).forEach((h) => {
    link(demo, h.demo);
    link(h.demo, demo);
  })));
  const seen = new Set();
  const sets = [];
  linked.forEach((_, start) => {
    if (seen.has(start)) return;
    seen.add(start);
    const set = [start];
    for (let i = 0; i < set.length; i++) {
      linked.get(set[i]).forEach((next) => {
        if (seen.has(next)) return;
        seen.add(next);
        set.push(next);
      });
    }
    sets.push(set);
  });
  return sets;
}

/** The demos in `demos` that share a highlight with another copy, one list
 *  per recording: the ones whose files are worth a look before
 *  findCoveredDemos decides. */
export function demosWithCopies(demos) {
  const current = (demos || []).filter(scanIsCurrent);
  return copySets(current, holdersByHighlight(current));
}

/** Whether `keeper` can stand in for `demo`: its file is there, and it has
 *  no fault `demo` doesn't have. */
function canStandIn(keeper, demo, gone) {
  return !gone.has(keeper)
    && (!keeper.damage || !!demo.damage)
    && (keeper.no_camera_data !== true || demo.no_camera_data === true);
}

/** One recording's copies, best first (the file's header says why this order). */
function copiesBestFirst(set, { gone, added }) {
  const byPiece = first((d) => set.some((o) => o !== d && isSplitPieceOf(d, o)));
  const byPlaying = first((d) => !gone.has(d) && !d.damage && d.no_camera_data !== true);
  return bestFirst(set, (a, b) => byPiece(a, b) || byPlaying(a, b), {
    demoOf: (d) => d,
    tieBreak: first((d) => !added?.has(d)),
  });
}

/**
 * The demos in `demos` that are covered by copies that stay.
 * - `gone`: demos whose file isn't on disk (a Set);
 * - `added`: the demos a scan just added (a Set), when the question is what
 *   to do with those: a demo already in the project then leaves only when
 *   the added ones hold all its highlights. Null asks about the whole project;
 * - `mayLeave(demo)`: false for a demo that has to stay whatever covers it.
 *
 * Returns `[{ demo, keepers, moves }]`, each recording's better copies first,
 * so their work is moved first: `keepers` are the staying demos its
 * highlights are in, best first, and `moves` has one `{ from, to, keeper, at }` per
 * highlight, `at` being where `from`'s first kill sits among `to`'s.
 */
export function findCoveredDemos(demos, { gone = new Set(), added = null, mayLeave = () => true } = {}) {
  const current = (demos || []).filter(scanIsCurrent);
  const holders = holdersByHighlight(current);
  return copySets(current, holders).flatMap((set) => {
    const order = copiesBestFirst(set, { gone, added });
    const holdersIn = (streak, demo, staying) => (holders.get(streak) || [])
      .filter((h) => staying.has(h.demo) && canStandIn(h.demo, demo, gone));
    const isCovered = (demo, staying) => demo.streaks.length > 0
      && demo.streaks.every((s) => holdersIn(s, demo, staying).length > 0);

    const staying = new Set(set);
    const leaving = [];
    [...order].reverse().forEach((demo) => {
      staying.delete(demo);
      if ([demo, ...leaving].every((d) => isCovered(d, staying))) leaving.push(demo);
      else staying.add(demo);
    });

    // Putting one back only adds to what stays, so the others stay covered.
    const addedStaying = new Set([...staying].filter((d) => added?.has(d)));
    leaving.filter((d) => !mayLeave(d) || (added && !added.has(d) && !isCovered(d, addedStaying)))
      .forEach((d) => {
        leaving.splice(leaving.indexOf(d), 1);
        staying.add(d);
      });

    return leaving.reverse().map((demo) => {
      const moves = demo.streaks.map((from) => {
        const best = holdersIn(from, demo, staying)
          .reduce((a, b) => (order.indexOf(b.demo) < order.indexOf(a.demo) ? b : a));
        return { from, to: best.streak, keeper: best.demo, at: best.at };
      });
      const used = new Set(moves.map((m) => m.keeper));
      return { demo, keepers: order.filter((d) => used.has(d)), moves };
    });
  });
}

/** The maps a multi-map demo recorded after its first (the only one its
 *  highlights come from) that none of `demos` is the Split Maps piece of. */
export function laterMapsWithoutPiece(demo, demos) {
  const maps = demo.signon_maps || [];
  const stem = fileStem(demo.path);
  const pieces = new Set(demos.filter((d) => isSplitPieceOf(d, demo)).map((d) => fileStem(d.path)));
  return maps.filter((_, i) => i > 0 && !splitPieceStems(stem, maps, i).some((name) => pieces.has(name)));
}
