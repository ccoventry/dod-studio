// demo_copies.js
// Identical copies of a demo under another name (#21). Two rows for one
// demo would capture every highlight twice, so a scan adds only the first.

import { directoryUnknown, isDamagedDemo, scannedCutOff } from './repair_view.js';

/** Whether `demo` is a fuller copy than `original`, which has its key: with
 *  its end, where that one was cut off before it (#2059). Where an older build
 *  didn't note that, only one that reads whole. */
const isFuller = (demo, original) => (scannedCutOff(original)
  ? !scannedCutOff(demo)
  : directoryUnknown(original) && !isDamagedDemo(demo) && !directoryUnknown(demo));

/**
 * Splits freshly scanned demos into the ones to add to the queue and the
 * identical copies to skip. A copy is a demo whose file key (size + first
 * 64 KB) matches a queued demo at another path, or one earlier in this scan.
 * A rescan of a queued path is never a copy, and a demo with no key can't be
 * checked, so it's kept. So is a demo with its end beside one cut off before it:
 * an interrupted copy can have the whole one's key (#2059).
 *
 * @returns {{ keep: object[], copies: { demo: object, sameAs: object }[] }}
 */
export function splitIdenticalCopies(queued, scanned) {
  const queuedPaths = new Set(queued.map((d) => d.path));
  const byKey = new Map();
  // A queued demo scanned again counts as its file is now.
  const rescans = new Map(scanned.map((d) => [d.path, d]));
  queued.map((d) => rescans.get(d.path) ?? d).forEach((d) => {
    // Of queued demos with one key, a whole one before a cut-off one.
    if (d.file_key && (!byKey.has(d.file_key) || isFuller(d, byKey.get(d.file_key)))) byKey.set(d.file_key, d);
  });
  const keep = [];
  const copies = [];
  scanned.forEach((demo) => {
    const original = demo.file_key ? byKey.get(demo.file_key) : undefined;
    if (original && isFuller(demo, original)) {
      byKey.set(demo.file_key, demo);
      keep.push(demo);
      return;
    }
    if (!queuedPaths.has(demo.path) && original && original.path !== demo.path) {
      copies.push({ demo, sameAs: original });
      return;
    }
    if (demo.file_key && !byKey.has(demo.file_key)) byKey.set(demo.file_key, demo);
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
