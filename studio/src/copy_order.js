// copy_order.js
// Which of several copies of one recording is the best one (#1584): shared by
// the choice per highlight (same_highlight.js) and per demo
// (covered_demos.js), which each put their own rules before the length.
//
// A repaired copy (Studio's own `<name>_repaired`, and its Split Maps pieces)
// reads as undamaged, and can be longer than the whole demo: a repair ramps up
// to each join over as many as 3,000 frames, more only for a gap that took
// longer than those (analysis/src/repair/snapshot.rs). So the longer copy alone
// would keep it, freeze and all, over the whole demo. Beside a whole copy
// (givesWayToWhole) it comes after that one instead.
//
// Pure: nothing here touches the page, the disk or the queue.

import { isRepairOf, repairedFrom } from './repaired_names.js';

/** A file time to sort by: none sorts last. */
function modifiedSecs(demo) {
  return Number.isFinite(demo.modified_unix_secs) ? demo.modified_unix_secs : Number.MAX_SAFE_INTEGER;
}

/** True when the demo plays as it is: not damaged partway (#811), not
 *  missing from disk (#21), and with its camera data (#1134). */
export function plays(demo) {
  return !demo.damage && !demo.missing && demo.no_camera_data !== true;
}

/** How much longer than the whole demo a repaired copy can be: the smaller of
 *  this share of its length and these frames, three gaps' worth. One gap made
 *  ci_fixture.dem 5,195 frames longer, 3.5% of the repaired copy. */
const REPAIRED_EXTRA_SHARE = 0.1;
const REPAIRED_EXTRA_FRAMES = 20000;

const framesOf = (demo) => demo.playback_frames || 0;

/**
 * Whether `demo` is a repaired copy beside a whole one in `demos`, all copies
 * of one recording: one that plays with no connection stall to stop it (#2297),
 * was never repaired and is about as long. Not the demo it was repaired from,
 * whatever its scan says: something in it needed the repair.
 */
export function givesWayToWhole(demo, demos) {
  return wholeCopiesBeside(demo, demos).length > 0;
}

/** The fewest frames the whole demo can have beside a repaired copy of `frames`. */
export function leastOfWhole(frames) {
  return frames - Math.min(frames * REPAIRED_EXTRA_SHARE, REPAIRED_EXTRA_FRAMES);
}

function wholeCopiesBeside(demo, demos) {
  if (repairedFrom(demo.path) === null) return [];
  const least = leastOfWhole(framesOf(demo));
  return demos.filter((o) => plays(o) && !(o.stall_stop_secs > 0) && framesOf(o) >= least
    && repairedFrom(o.path) === null && !isRepairOf(demo.path, o.path));
}

/** Two recordings' lengths (frames) within this share of the longest tied copy count
 *  as the same length: a rewritten copy (converted, patched, probed) gains
 *  or loses a frame or two, a cut-short copy far more. */
const SAME_LENGTH_SHARE = 0.01;

/** Each item's length in frames, a repaired copy's no longer than the whole
 *  one's beside it. */
function lengthsOf(run, demoOf) {
  const demos = run.map(demoOf);
  return (e) => {
    const wholes = wholeCopiesBeside(demoOf(e), demos).map(framesOf);
    const frames = framesOf(demoOf(e));
    return wholes.length > 0 ? Math.min(frames, Math.max(...wholes)) : frames;
  };
}

/** The length tie-breakers for items equal on everything before them: the
 *  copies within SAME_LENGTH_SHARE of the longest first, as one equal tier,
 *  then the shorter ones longest first; each tier with a repaired
 *  copy after a whole one, then one with a connection stall last (#2297: a
 *  repair of only a stall leaves the length as it was), then by `tieBreak`,
 *  then older file first, then by path. Measured against the longest rather than pair by pair, so three
 *  near-equal lengths can't chain into an order that depends on where the sort
 *  starts (#1590). */
function byLengthThenAge(run, demoOf, tieBreak) {
  const frames = lengthsOf(run, demoOf);
  const longest = Math.max(...run.map(frames));
  const equalToLongest = (e) => longest - frames(e) <= longest * SAME_LENGTH_SHARE;
  const demos = run.map(demoOf);
  const byWhole = first((e) => !givesWayToWhole(demoOf(e), demos));
  const byStall = first((e) => !(demoOf(e).stall_stop_secs > 0));
  return [...run].sort((a, b) => (Number(equalToLongest(b)) - Number(equalToLongest(a)))
    || (equalToLongest(a) ? 0 : frames(b) - frames(a))
    || byWhole(a, b)
    || byStall(a, b)
    || tieBreak(a, b)
    || (modifiedSecs(demoOf(a)) - modifiedSecs(demoOf(b)))
    || String(demoOf(a).path).localeCompare(String(demoOf(b).path)));
}

/** Compares by a yes/no question: the items it is true for come first. */
export function first(yes) {
  return (a, b) => Number(!!yes(b)) - Number(!!yes(a));
}

/**
 * `items` best first: by `beforeLength`, then the longer recording, then
 * `tieBreak`, the older file and the path (byLengthThenAge). `demoOf(item)`
 * is the demo an item stands for.
 */
export function bestFirst(items, beforeLength, { demoOf = (e) => e.demo, tieBreak = () => 0 } = {}) {
  const sorted = [...items].sort(beforeLength);
  const ordered = [];
  for (let from = 0; from < sorted.length;) {
    let to = from + 1;
    while (to < sorted.length && beforeLength(sorted[from], sorted[to]) === 0) to += 1;
    ordered.push(...byLengthThenAge(sorted.slice(from, to), demoOf, tieBreak));
    from = to;
  }
  return ordered;
}
