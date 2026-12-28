// better_copy.js
// Whether the project has a better copy of a demo that is still in it (#1584): the
// demo is damaged partway or shorter, and another copy of the recording plays to its
// end with all its highlights. A covered demo leaves by itself (covered_demos.js), but
// a damaged one stays while Repair may bring something back, however good the other
// copy is, and nothing said so. The new look's Demos page says it with a Switch
// (better_copy_notice.js).
//
// Pure: nothing here touches the page, the disk or the queue.

import { canStandIn, copiesBestFirst, copyHolders, cutOffMoves, isWholeCopy } from './covered_demos.js';
import { recordingKind } from './same_highlight.js';
import { repairedFrom } from './repaired_names.js';
import { scannedCutOff } from './repair_view.js';
import { scanIsCurrent } from './scan_version.js';

/** What is wrong with the copy that has a better one. */
export const WORSE = Object.freeze({ DAMAGED: 'damaged', CUT_OFF: 'cutOff', SHORTER: 'shorter', OTHER: 'other' });

/** How much longer the better copy must be to be called longer: a rewritten copy
 *  gains or loses a frame or two. */
const LONGER_SHARE = 0.01;

function whatIsWorse(demo, better) {
  if (scannedCutOff(demo)) return WORSE.CUT_OFF;
  if (demo.damage) return WORSE.DAMAGED;
  const more = (better.playback_frames || 0) - (demo.playback_frames || 0);
  return more > (better.playback_frames || 0) * LONGER_SHARE ? WORSE.SHORTER : WORSE.OTHER;
}

/** Whether two demos can be one recording, before their kills are compared. */
function mayBeCopies(a, b) {
  const kind = recordingKind(a);
  return kind !== null && kind === recordingKind(b) && !!a.map_name
    && String(a.map_name).toLowerCase() === String(b.map_name || '').toLowerCase();
}

/**
 * The best copy of `demo` in `demos` that is better than it and has all of it the scan
 * could read: `{ better, worse, repaired, moves }`, or null. `worse` is one of WORSE,
 * `repaired` whether the better one is a repaired copy, and `moves` findCoveredDemos'
 * for it. A demo with no highlights is told by its file's size and start alone, as a
 * copy damaged on the way keeps both.
 */
export function betterCopyOf(demo, demos) {
  if (demo.missing || !scanIsCurrent(demo) || !(demo.signon_maps?.length > 0)) return null;
  const others = demos.filter((d) => d !== demo && scanIsCurrent(d) && !d.missing && mayBeCopies(demo, d));
  if (others.length === 0) return null;
  const holders = copyHolders([demo, ...others]);
  const none = new Set();
  const isCopy = (d) => (demo.streaks?.length > 0
    ? cutOffMoves(demo, [d], holders) !== null
    : !!demo.damage && !!demo.file_key && d.file_key === demo.file_key);
  const copies = others.filter((d) => canStandIn(d, demo, none) && isWholeCopy(d, demo) && isCopy(d));
  const [better] = copiesBestFirst([demo, ...copies], { gone: none });
  if (better === demo) return null;
  return { better, worse: whatIsWorse(demo, better), repaired: repairedFrom(better.path) !== null, moves: cutOffMoves(demo, [better], holders) };
}
