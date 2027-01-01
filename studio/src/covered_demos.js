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
// A demo that recorded several maps lists highlights from the first one only
// (split_carry.js), so its highlights can't speak for the later maps. It
// leaves only when all of it is in demos that stay: the Split Maps pieces of
// every map, as long together as it is, or another whole copy of the recording.
//
// A damaged demo is read only up to its first gap, so neither its highlights
// nor its map list speak for what Repair can bring back after it. Nothing in
// another file proves it has that part (a copy padded with zeros is as large,
// and reads as more frames), so a demo with such a part never leaves, and it
// never stands in for another. The exception is a copy just added that was cut
// off before its end, beside the whole demo of its size and start (cutOffCopies).
//
// A repaired copy's Split Maps pieces (`<name>_repaired_split…`, or a later
// repair's `<name>_repaired-2_split…`) are pieces of the original like its own
// (#2425): Repair & Split writes them from it, and they are held to the same
// tests. A damaged demo with a part Repair can read past still never leaves
// beside them, as above: they hold what one repair brought back, and nothing
// proves that is all the original holds (a repair can still be refused, #2297).
//
// Which copy is worst: one that isn't a Split Maps piece of another here, then
// one that doesn't play, then one whose kill clock is stuck, then the shorter
// (lengths within 1% are equal), then a repaired copy beside a whole one
// (copy_order.js; its Split Maps piece doesn't come first for being a piece, so
// neither takes the whole one's place), then one with a connection stall, then
// one being added over one already in the project, the newer file, the path.
// The owner's work doesn't count: it moves to the copy that stays
// (covered_demo_work.js).
//
// Who takes part: only a demo scanned by this version of highlight detection
// (an older scan can list its highlights differently). A demo whose file is
// gone holds nothing, and a demo cut off at its end or one with no camera
// data or no kill clock never stands in for one without that fault. Of two
// that start the same and end differently, one is a damaged copy: when the scan
// can't tell which, neither stands in for the other, as the one left out could
// be the whole one (#1972).
//
// Pure: nothing here touches the page, the disk or the queue.

import { bestFirst, first, plays } from './copy_order.js';
import { hasKillClock } from './kill_clock.js';
import { fileStem } from './repaired_names.js';
import { heldByCopies, isPieceNameOfMap, isSplitPieceOf, piecesFirst, plainMapName, recordingKind } from './same_highlight.js';
import { scanIsCurrent } from './scan_version.js';
import { eitherIsDamaged } from './demo_identity.js';
import { scannedCutOff } from './repair_view.js';

/** Frames a whole copy of a multi-map recording, or its Split Maps pieces
 *  together, may be short by: a rewrite loses a frame or two, a copy cut off
 *  in its last map far more. */
const WHOLE_COPY_FRAMES = 2;

/** Pieces of a repaired copy count as the original's (the file's header). */
const REPAIRED = { repaired: true };

/** The least a damaged demo must have left unread for Repair to find
 *  recording in it: it resumes only at a run of 5,000 frames averaging 30
 *  bytes or more (analysis/src/repair/frame_walk.rs, MIN_RUN_FRAMES and
 *  BYTES_PER_FRAME_LOW; a test there checks this line). A demo cut off at its
 *  end has under 1 KB unread. */
export const REPAIRABLE_BYTES = 5000 * 30;

/** Whether Repair may bring back part of `demo` that its scan couldn't read. */
export function hasUnreadPart(demo) {
  return !!demo.damage && !(demo.damage.bytes_unread < REPAIRABLE_BYTES);
}

/** Whether the scan saw all that `demo` holds, so its highlights and map
 *  list can be judged: every byte that matters was read, and its maps are known. */
function isReadWhole(demo) {
  return !hasUnreadPart(demo) && demo.signon_maps?.length > 0;
}

/**
 * Each highlight (the streak object) -> the copies holding it, `[{ demo,
 * streak, at }]`. The slow part: it compares every highlight in `demos`. Two
 * demos match or not whatever else is in the list, so one answer serves
 * demosWithCopies and findCoveredDemos, for these demos or fewer of them.
 */
export function copyHolders(demos) {
  const holders = new Map();
  heldByCopies((demos || []).filter(scanIsCurrent)).forEach(({ inner, outer, at }) => {
    if (!holders.has(inner.streak)) holders.set(inner.streak, []);
    holders.get(inner.streak).push({ demo: outer.demo, streak: outer.streak, at });
  });
  return holders;
}

/** The demos joined by a shared highlight, as lists: the copies of one recording. */
function copySets(demos, holders) {
  const present = new Set(demos);
  const linked = new Map();
  const link = (a, b) => {
    if (!linked.has(a)) linked.set(a, new Set());
    linked.get(a).add(b);
  };
  demos.forEach((demo) => (demo.streaks || []).forEach((s) => (holders.get(s) || []).forEach((h) => {
    if (!present.has(h.demo)) return;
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
export function demosWithCopies(demos, holders = copyHolders(demos)) {
  return copySets((demos || []).filter(scanIsCurrent), holders);
}

/** The demos in `all` that are Split Maps pieces of one of `demos`: a later
 *  map's piece shares no highlight with its original, so demosWithCopies
 *  doesn't list it, but whether the original can leave depends on it. */
export function piecesOf(demos, all) {
  const originals = demos.filter((d) => (d.signon_maps || []).length > 1);
  return all.filter((d) => originals.some((o) => isSplitPieceOf(d, o, REPAIRED)));
}

/** Whether `keeper` can stand in for `demo`: its file is there and was read
 *  to its end, it has no fault `demo` doesn't have, and it isn't one that may
 *  be a damaged copy of `demo`. */
export function canStandIn(keeper, demo, gone) {
  return !gone.has(keeper)
    && !hasUnreadPart(keeper)
    && (!keeper.damage || !!demo.damage)
    && (keeper.no_camera_data !== true || demo.no_camera_data === true)
    && (hasKillClock(keeper) || !hasKillClock(demo))
    && !eitherIsDamaged(keeper, demo);
}

/** One recording's copies, best first (the file's header says why this order). */
export function copiesBestFirst(set, { gone, added }) {
  const byPiece = piecesFirst(set, { ...REPAIRED, there: set.filter((d) => !gone.has(d)) });
  const byPlaying = first((d) => !gone.has(d) && plays({ ...d, missing: false }));
  const byClock = first(hasKillClock);
  return bestFirst(set, (a, b) => byPiece(a, b) || byPlaying(a, b) || byClock(a, b), {
    demoOf: (d) => d,
    tieBreak: first((d) => !added?.has(d)),
  });
}

/** Whether `copy`, a copy of `demo`'s recording, holds all of it: undamaged,
 *  the same maps, and no shorter. */
export function isWholeCopy(copy, demo) {
  return !copy.damage && demo.signon_maps.every((map, i) => copy.signon_maps?.[i] === map)
    && isAsLong(copy.playback_frames, demo);
}

function isAsLong(frames, demo) {
  return (frames || 0) >= (demo.playback_frames || 0) - WHOLE_COPY_FRAMES;
}

/** Whether `piece` is the Split Maps piece of `demo`'s map `index`: its name
 *  and the map in it. A later map's piece left over from another recording
 *  that had this name and the same map there can't be told apart: a later map
 *  shares no highlight with its original. */
function isPieceOfMap(piece, demo, index) {
  return recordingKind(piece) === recordingKind(demo) && isSplitPieceOf(piece, demo, REPAIRED)
    && plainMapName(piece.signon_maps[0]).toLowerCase() === plainMapName(demo.signon_maps[index]).toLowerCase()
    && isPieceNameOfMap(fileStem(piece.path), fileStem(demo.path), demo.signon_maps, index, REPAIRED);
}

/** Whether the Split Maps pieces in `demos` hold all of `demo`: an undamaged
 *  one for every map, as long together as it is. The scan gives no length per
 *  map, and a piece split from a cut-off copy reads as undamaged, so only the
 *  sum shows that one is short. Split's own pieces are never shorter together
 *  (10 demos of 8 recorders, 2 to 7 maps: 3 frames more per cut). The first
 *  map's piece must be one of `copies`: another recording's piece of the same
 *  name shares no highlight, and its length would hide a short later one. */
function piecesHoldAll(demo, demos, copies) {
  const lengths = demo.signon_maps.map((_, i) => Math.max(0, ...demos
    .filter((d) => !d.damage && (i > 0 || copies.has(d)) && isPieceOfMap(d, demo, i)).map((d) => d.playback_frames || 0)));
  return lengths.every((n) => n > 0) && isAsLong(lengths.reduce((a, b) => a + b, 0), demo);
}

/** Whether the maps `demo` recorded after its first are in `staying`;
 *  `copies` are the demos that share a highlight with it. */
function laterMapsHeld(demo, staying, copies, gone) {
  if ((demo.signon_maps || []).length < 2) return true;
  const able = staying.filter((d) => d !== demo && canStandIn(d, demo, gone));
  return piecesHoldAll(demo, able, copies) || able.some((d) => copies.has(d) && isWholeCopy(d, demo));
}

/** One recording's copies split into `staying` and `leaving` (best first) by
 *  their highlights alone, with the order they were judged in. */
function splitByHighlights(set, { holdersIn, gone, added, mayLeave }) {
  const order = copiesBestFirst(set, { gone, added });
  const isCovered = (demo, staying) => demo.streaks.length > 0
    && demo.streaks.every((s) => holdersIn(s, demo, staying).length > 0);

  const staying = new Set(set);
  const covered = [];
  [...order].reverse().forEach((demo) => {
    staying.delete(demo);
    if ([demo, ...covered].every((d) => isCovered(d, staying))) covered.push(demo);
    else staying.add(demo);
  });

  // Putting one back only adds to what stays, so the others stay covered.
  const addedStaying = new Set([...staying].filter((d) => added?.has(d)));
  const leaving = covered.reverse()
    .filter((d) => isReadWhole(d) && mayLeave(d) && (!added || added.has(d) || isCovered(d, addedStaying)));
  return { order, leaving };
}

/**
 * The demos of `added` that are another in `demos` cut off before its end:
 * the other has their size and start and was read without a fault, so it has
 * what Repair could bring back of them (#2059). `[{ demo, wholes }]`. Whether
 * it lists their highlights too is for cutOffMoves.
 */
export function cutOffCopies(demos, added) {
  return demos.filter((d) => added.has(d) && d.file_key && scannedCutOff(d))
    .map((demo) => ({ demo, wholes: demos.filter((d) => d.file_key === demo.file_key && !d.damage && scanIsCurrent(d)) }))
    .filter(({ wholes }) => wholes.length > 0);
}

/** Each highlight of `demo` with the one in `keepers` that is the same, as
 *  findCoveredDemos' `moves`; null when one of them is in none. */
export function cutOffMoves(demo, keepers, holders) {
  const moves = (demo.streaks || []).map((from) => {
    const held = keepers.flatMap((keeper) => (holders.get(from) || []).filter((h) => h.demo === keeper))[0];
    return held && { from, to: held.streak, keeper: held.demo, at: held.at };
  });
  return moves.every(Boolean) ? moves : null;
}

/**
 * The demos in `demos` that are covered by copies that stay.
 * - `holders`: copyHolders' answer for `demos`, or for a list they are from;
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
export function findCoveredDemos(demos, { holders = copyHolders(demos), gone = new Set(), added = null, mayLeave = () => true } = {}) {
  const staying = new Set(demos || []);
  const holdersIn = (streak, demo, among) => (holders.get(streak) || [])
    .filter((h) => among.has(h.demo) && canStandIn(h.demo, demo, gone));
  const sets = demosWithCopies(demos, holders).map((set) => {
    const { order, leaving } = splitByHighlights(set, { holdersIn, gone, added, mayLeave });
    leaving.forEach((d) => staying.delete(d));
    return { copies: new Set(set), order, leaving };
  });

  // Only now: a later map's piece is a copy in a set of its own, and has to
  // be one that stays. Best first, so a whole copy put back can hold the
  // later maps of the ones after it.
  sets.forEach((set) => {
    set.leaving = set.leaving.filter((demo) => {
      const leaves = laterMapsHeld(demo, [...staying], set.copies, gone);
      if (!leaves) staying.add(demo);
      return leaves;
    });
  });

  return sets.flatMap(({ order, leaving }) => leaving.map((demo) => {
    const moves = demo.streaks.map((from) => {
      const best = holdersIn(from, demo, staying)
        .reduce((a, b) => (order.indexOf(b.demo) < order.indexOf(a.demo) ? b : a));
      return { from, to: best.streak, keeper: best.demo, at: best.at };
    });
    const used = new Set(moves.map((m) => m.keeper));
    return { demo, keepers: order.filter((d) => used.has(d)), moves };
  }));
}
