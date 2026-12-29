// better_copy.js
// Whether the project has a better copy of a demo that is still in it (#1584): the
// demo is damaged partway or shorter, and another copy of the recording plays to its
// end with all its highlights. A covered demo leaves by itself (covered_demos.js), but
// a damaged one stays while Repair may bring something back, however good the other
// copy is, and nothing said so. The new look's Demos page says it with a Switch
// (better_copy_notice.js).
//
// A demo damaged at a gap is read only up to it, so its highlights, maps and length say
// nothing of the rest. Another copy is called good for it only when its file is about as
// large, or it is the whole of what a repair of this very demo gave: a short cut that
// ends past the gap has less than Repair could bring back.
//
// Pure: nothing here touches the page, the disk or the queue.

import { canStandIn, copiesBestFirst, copyHolders, cutOffMoves, hasUnreadPart, isWholeCopy } from './covered_demos.js';
import { givesWayToWhole } from './copy_order.js';
import { hasKillClock } from './kill_clock.js';
import { fileStem, isRepairOf, repairedFrom } from './repaired_names.js';
import { recordingKind } from './same_highlight.js';
import { scannedCutOff } from './repair_view.js';
import { scanIsCurrent } from './scan_version.js';

/** What is wrong with the copy that has a better one. */
export const WORSE = Object.freeze({ DAMAGED: 'damaged', CUT_OFF: 'cutOff', SHORTER: 'shorter', REPAIRED: 'repaired', OTHER: 'other' });

/** How much longer the better copy must be to be called longer, and how much smaller its
 *  file can be than a damaged one's and still have all of it: a rewritten copy gains or
 *  loses a frame or two. */
export const SAME_SHARE = 0.01;

/** A demo's file size in bytes, which its key starts with (`<size>-<hash>`). */
export const sizeOf = (demo) => Number(/^(\d+)-/.exec(demo.file_key || '')?.[1] ?? NaN);

/** Whether the demo at `path` is a repaired copy of the one at `original`, not a Split
 *  Maps piece of one, nor a repaired copy of a piece. */
export function isWholeRepairOf(path, original) {
  return isRepairOf(path, original) && /^(_repaired(-\d+)?)+$/.test(fileStem(path).slice(fileStem(original).length));
}

/** Whether `better` has what `demo`'s scan couldn't read of it, as far as can be told. */
function hasUnread(better, demo) {
  return !hasUnreadPart(demo) || isWholeRepairOf(better.path, demo.path)
    || sizeOf(better) >= sizeOf(demo) * (1 - SAME_SHARE);
}

/** What `demo` lacks that `better` has (WORSE), or null when only the files' age or names
 *  put one before the other. */
function whatIsWorse(demo, better) {
  if (scannedCutOff(demo) && !hasUnreadPart(demo)) return WORSE.CUT_OFF;
  if (demo.damage) return WORSE.DAMAGED;
  if (givesWayToWhole(demo, [better])) return WORSE.REPAIRED;
  const more = (better.playback_frames || 0) - (demo.playback_frames || 0);
  if (more > (better.playback_frames || 0) * SAME_SHARE) return WORSE.SHORTER;
  const faultOnlyIn = (has) => has(demo) && !has(better);
  const faults = [(d) => d.no_camera_data === true, (d) => !hasKillClock(d), (d) => d.stall_stop_secs > 0];
  return faults.some(faultOnlyIn) ? WORSE.OTHER : null;
}

/** Whether `better` is the whole demo beside `demo`, a repaired copy: a repair adds frames
 *  of its own at each gap, so the whole one can be the shorter. */
function isWholeBeside(better, demo) {
  return givesWayToWhole(demo, [better]) && demo.signon_maps.every((map, i) => better.signon_maps?.[i] === map);
}

/** The demos of `demos` that may be copies of `demo`: those that share a highlight with
 *  it, or, for one with none, `known` to be one or, damaged before its first highlight,
 *  of its file's size and start. */
function copiesOf(demo, demos, holders, known) {
  if (demo.streaks?.length > 0) return [...new Set(demo.streaks.flatMap((s) => (holders.get(s) || []).map((h) => h.demo)))];
  if (known) return [known];
  if (!demo.damage) return [];
  return demos.filter((d) => d !== demo && d.file_key === demo.file_key && recordingKind(d) !== null && recordingKind(d) === recordingKind(demo));
}

/**
 * The best copy of `demo` in `demos` that is better than it and has all of it the scan
 * could read: `{ better, worse, repaired, moves }`, or null. `worse` is one of WORSE,
 * `repaired` whether the better one is a repaired copy, and `moves` findCoveredDemos'
 * for it. `holders` is copyHolders' answer for `demos`, the slow part. `known`: one of
 * `demos` that is known to be of the same recording, whatever its highlights.
 */
export function betterCopyOf(demo, demos, holders = copyHolders(demos), known = null) {
  if (demo.missing || !scanIsCurrent(demo) || !(demo.signon_maps?.length > 0)) return null;
  const none = new Set();
  const isGood = (d) => !d.missing && scanIsCurrent(d) && canStandIn(d, demo, none) && (isWholeCopy(d, demo) || isWholeBeside(d, demo))
    && hasUnread(d, demo) && cutOffMoves(demo, [d], holders) !== null;
  const copies = copiesOf(demo, demos, holders, known).filter(isGood);
  if (copies.length === 0) return null;
  const [better] = copiesBestFirst([demo, ...copies], { gone: none });
  const worse = better === demo ? null : whatIsWorse(demo, better);
  if (!worse) return null;
  return { better, worse, repaired: repairedFrom(better.path) !== null, moves: cutOffMoves(demo, [better], holders) };
}
