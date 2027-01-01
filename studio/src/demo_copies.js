// demo_copies.js
// Identical copies of a demo under another name (#21). Two rows for one
// demo would capture every highlight twice, so a scan adds only the first.

import { filesDiffer } from './demo_identity.js';
import { pathKey, samePath } from './path_display.js';
import { directoryUnknown, isDamagedDemo, scannedCutOff } from './repair_view.js';

/** Whether `demo` is a fuller copy than `original`, which has its key and no
 *  end to compare: with its end, where that one was cut off before it (#2059).
 *  Where an older build didn't note that, only one that reads whole. */
const isFuller = (demo, original) => (scannedCutOff(original)
  ? !scannedCutOff(demo)
  : directoryUnknown(original) && !isDamagedDemo(demo) && !directoryUnknown(demo));

/** The one of `twins`, demos with `demo`'s key, that it is an identical copy
 *  of: one that ends the same, else one whose end isn't known and may, a whole
 *  one before one that was cut off. */
function originalOf(demo, allTwins) {
  const twins = allTwins.filter((d) => !filesDiffer(d, demo));
  const sameEnd = demo.file_tail && twins.find((d) => d.file_tail === demo.file_tail);
  if (sameEnd) return sameEnd;
  const maybe = twins.filter((d) => !isFuller(demo, d));
  return maybe.find((d) => !scannedCutOff(d) && !directoryUnknown(d)) ?? maybe[0];
}

/** Of `scanned`, those not taken out of the queue while the scan ran: a demo in
 *  `asked` (the queue as the scan began) with no row in `queued` now was removed
 *  or swapped for its repaired copy, and reading it again must not bring it back. */
export function withoutRemoved(scanned, asked, queued) {
  const rows = new Set(queued.map((d) => pathKey(d.path)));
  const removed = new Set(asked.map((d) => pathKey(d.path)).filter((path) => !rows.has(path)));
  return scanned.filter((d) => !removed.has(pathKey(d.path)));
}

/**
 * Splits freshly scanned demos into the ones to add to the queue and the
 * identical copies to skip. A copy is a demo whose file key (size + first
 * 64 KB) matches a queued demo at another path, or one earlier in this scan,
 * unless the two are known to end differently (#1972), or the scan read both
 * whole and they differ (`file_full`, #1584).
 * A rescan of a queued path is never a copy, and a demo with no key can't be
 * checked, so it's kept. So is a demo with its end beside one cut off before it:
 * an interrupted copy can have the whole one's key (#2059).
 *
 * @returns {{ keep: object[], copies: { demo: object, sameAs: object }[] }}
 */
export function splitIdenticalCopies(queued, scanned) {
  const queuedPaths = new Set(queued.map((d) => pathKey(d.path)));
  const byKey = new Map();
  const remember = (d) => {
    if (d.file_key) byKey.set(d.file_key, [...(byKey.get(d.file_key) ?? []), d]);
  };
  // A queued demo scanned again counts as its file is now.
  const rescans = new Map(scanned.map((d) => [pathKey(d.path), d]));
  queued.map((d) => rescans.get(pathKey(d.path)) ?? d).forEach(remember);
  const keep = [];
  const copies = [];
  scanned.forEach((demo) => {
    const original = demo.file_key ? originalOf(demo, byKey.get(demo.file_key) ?? []) : undefined;
    if (!queuedPaths.has(pathKey(demo.path)) && original && !samePath(original.path, demo.path)) {
      copies.push({ demo, sameAs: original });
      return;
    }
    remember(demo);
    keep.push(demo);
  });
  return { keep, copies };
}

/**
 * The copies a scan skipped (`scan_manager::ScanCopy`), split into the
 * protocol-47 originals an in-place convert kept (#1553) and the rest. A
 * kept original is the same recording as its converted demo but not the
 * same file (its protocol differs), so it is never offered in a row's place;
 * it is only said why it wasn't added.
 *
 * @returns {{ kept: object[], rest: object[] }}
 */
export function splitKeptOriginals(copies) {
  const kept = [];
  const rest = [];
  (copies || []).forEach((c) => (c.kept_original ? kept : rest).push(c));
  return { kept, rest };
}
