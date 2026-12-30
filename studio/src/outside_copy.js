// outside_copy.js
// Which of a demo's other copies on this PC, none of them in the project, is a better one
// (#1584): better_copy.js's question for files that aren't scanned here. The backend
// remembers them (native::known_demos): their size, their length and maps, and for one
// that Studio scanned what was wrong with it. Their highlights aren't known, so Switch
// scans the file first and decides again (copy_switch.js).
//
// Pure: nothing here touches the page, the disk or the queue.

import { SAME_SHARE, WORSE, isWholeRepairOf, sizeOf } from './better_copy.js';
import { first, leastOfWhole } from './copy_order.js';
import { hasUnreadPart } from './covered_demos.js';
import { lengthSecs } from './demos_page_logic.js';
import { pathKey } from './path_display.js';
import { scannedCutOff } from './repair_view.js';
import { isNamedPieceOf, isRepairOf, repairedFrom } from './repaired_names.js';

/** A map's name as Studio's lists have it, whichever read gave it. */
const mapName = (map) => String(map).toLowerCase().replace(/^maps\//, '').replace(/\.bsp$/, '');

/** Whether `copy` recorded the maps `demo` did. A damaged demo's list ends at its first
 *  gap; a Split Maps piece's original has more, and the piece stays. */
function hasItsMaps(copy, demo) {
  const [own, other] = [demo.signon_maps || [], copy.maps || []];
  const more = other.length > own.length && !(demo.damage && !isNamedPieceOf(demo.path, copy.path));
  return own.length > 0 && !more && own.every((map, i) => other[i] !== undefined && mapName(other[i]) === mapName(map));
}

/** Whether nothing a scan said of `copy` makes it no better than `demo`. */
function isFit(copy, demo) {
  const scan = copy.scan;
  return !scan || (!scan.damaged && !(scan.noCameraData && !demo.no_camera_data) && !(scan.stalls && !(demo.stall_stop_secs > 0)));
}

/** What `demo` lacks that `copy` has (WORSE), or null. `own` and `copy.lengthSecs` are
 *  their lengths in seconds. */
function whatIsWorse(demo, copy, own) {
  const secs = copy.lengthSecs;
  const [repaired, copyRepaired] = [demo, copy].map(({ path }) => repairedFrom(path) !== null);
  if (demo.damage) {
    const unread = hasUnreadPart(demo);
    const hasAll = !unread || isWholeRepairOf(copy.path, demo.path) || copy.size >= sizeOf(demo) * (1 - SAME_SHARE);
    if (!hasAll || secs < own * (1 - SAME_SHARE)) return null;
    return scannedCutOff(demo) && !unread ? WORSE.CUT_OFF : WORSE.DAMAGED;
  }
  if (repaired && !copyRepaired) {
    // A repair changes the size: one of the same size is this repaired one under another name.
    const isBackup = !copy.scan && copy.size === sizeOf(demo);
    return !isBackup && secs * demo.tickrate >= leastOfWhole(demo.playback_frames) ? WORSE.REPAIRED : null;
  }
  // A repair adds to the length, so a repaired copy is longer only when this one is short beside the whole.
  const least = copyRepaired && !repaired ? leastOfWhole(secs * demo.tickrate) / demo.tickrate : secs;
  if (least - own > least * SAME_SHARE) return WORSE.SHORTER;
  const scan = copy.scan;
  const hasFault = !!scan && ((demo.no_camera_data === true && !scan.noCameraData) || (demo.stall_stop_secs > 0 && !scan.stalls));
  return hasFault && !copyRepaired && secs >= own * (1 - SAME_SHARE) ? WORSE.OTHER : null;
}

/**
 * The best of `copies` (the backend's OtherCopy) that is better than `demo`, as
 * betterCopyOf's answer with `outside` set (`better` is the copy), or null. `queued` are
 * the project's paths, as pathKey has them, in a Set: a copy in it is better_copy.js's.
 * One on a drive that is there comes first, then a scanned one, then one that was never
 * repaired, then the longest.
 */
export function betterOutside(demo, copies, queued) {
  const own = lengthSecs([demo]);
  if (demo.missing || own === null) return null;
  const better = copies.filter((copy) => copy.lengthSecs > 0 && !queued.has(pathKey(copy.path))
    // What it was repaired from needed the repair, whatever is known of it.
    && !isRepairOf(demo.path, copy.path) && hasItsMaps(copy, demo) && isFit(copy, demo))
    .map((copy) => ({ better: copy, worse: whatIsWorse(demo, copy, own), repaired: repairedFrom(copy.path) !== null, outside: true }))
    .filter(({ worse }) => worse !== null);
  return better.sort((a, b) => first((c) => !c.better.driveGone)(a, b) || first((c) => c.better.scan)(a, b)
    || first((c) => !c.repaired)(a, b) || b.better.lengthSecs - a.better.lengthSecs)[0] ?? null;
}
