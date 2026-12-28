// copy_order.js
// Which of several copies of one recording is the best one (#1584): shared by
// the choice per highlight (same_highlight.js) and per demo
// (covered_demos.js), which each put their own rules before the length.
//
// A repaired copy (Studio's own `<name>_repaired`, and its Split Maps pieces)
// reads as undamaged, and is longer than it should be: a repair adds up to
// 3,000 frames on each side of a gap it closes (analysis/src/repair, its
// joins' ramps). So the longer copy alone would keep it over the whole demo,
// whose gap it has as a freeze. Beside a whole copy (givesWayToWhole) it
// comes after that one instead, when no more than REPAIRED_EXTRA_SHARE longer.
//
// Pure: nothing here touches the page, the disk or the queue.

import { fileStem, repairedFrom } from './repaired_names.js';

/** A file time to sort by: none sorts last. */
function modifiedSecs(demo) {
  return Number.isFinite(demo.modified_unix_secs) ? demo.modified_unix_secs : Number.MAX_SAFE_INTEGER;
}

/** True when the demo plays as it is: not damaged partway (#811), not
 *  missing from disk (#21), and with its camera data (#1134). */
export function plays(demo) {
  return !demo.damage && !demo.missing && demo.no_camera_data !== true;
}

/**
 * Whether `demo` is a repaired copy beside a whole one in `demos`, all copies
 * of one recording: one that plays to its end and was never repaired. Not the
 * demo it was repaired from, whatever its scan says: something in it needed
 * the repair (a connection stall reads as no damage, #2297).
 */
export function givesWayToWhole(demo, demos) {
  return wholeCopiesBeside(demo, demos).length > 0;
}

function wholeCopiesBeside(demo, demos) {
  const source = repairedFrom(demo.path);
  if (source === null) return [];
  return demos.filter((o) => plays(o) && !(o.stall_stop_secs > 0) && repairedFrom(o.path) === null && fileStem(o.path) !== source);
}

/** Two recordings' lengths (frames) within this share of the longest tied copy count
 *  as the same length: a rewritten copy (converted, patched, probed) gains
 *  or loses a frame or two, a cut-short copy far more. */
const SAME_LENGTH_SHARE = 0.01;

/** How much of a repaired copy's length can be frames the repair added: 6,000
 *  a gap is 4% of a 5 minute recording (measured on ci_fixture.dem). */
const REPAIRED_EXTRA_SHARE = 0.1;

/** Each item's length in frames, a repaired copy's without the ones its
 *  repair may have added (the file's header). */
function lengthsOf(run, demoOf) {
  const demos = run.map(demoOf);
  const framesOf = (demo) => demo.playback_frames || 0;
  return (e) => {
    const frames = framesOf(demoOf(e));
    const whole = Math.max(0, ...wholeCopiesBeside(demoOf(e), demos).map(framesOf));
    return whole >= frames * (1 - REPAIRED_EXTRA_SHARE) ? Math.min(frames, whole) : frames;
  };
}

/** The length tie-breakers for items equal on everything before them: the
 *  copies within SAME_LENGTH_SHARE of the longest first, as one equal tier,
 *  then the shorter ones longest first; each tier with a repaired
 *  copy after a whole one, then by `tieBreak`, then older file first, then by
 *  path. Measured against the longest rather than pair by pair, so three
 *  near-equal lengths can't chain into an order that depends on where the sort
 *  starts (#1590). */
function byLengthThenAge(run, demoOf, tieBreak) {
  const frames = lengthsOf(run, demoOf);
  const longest = Math.max(...run.map(frames));
  const equalToLongest = (e) => longest - frames(e) <= longest * SAME_LENGTH_SHARE;
  const demos = run.map(demoOf);
  const byWhole = first((e) => !givesWayToWhole(demoOf(e), demos));
  return [...run].sort((a, b) => (Number(equalToLongest(b)) - Number(equalToLongest(a)))
    || (equalToLongest(a) ? 0 : frames(b) - frames(a))
    || byWhole(a, b)
    || tieBreak(a, b)
    || (modifiedSecs(demoOf(a)) - modifiedSecs(demoOf(b)))
    || String(demoOf(a).path).localeCompare(String(demoOf(b).path)));
}

/** Compares by a yes/no question: the items it is true for come first. */
export function first(yes) {
  return (a, b) => Number(yes(b)) - Number(yes(a));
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
