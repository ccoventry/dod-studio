// demo_copies.js
// Identical copies of a demo under another name (#21). Two rows for one
// demo would capture every highlight twice, so a scan adds only the first.

import { endsDiffer } from './demo_identity.js';

/**
 * Splits freshly scanned demos into the ones to add to the queue and the
 * identical copies to skip. A copy is a demo whose file key (size + first
 * 64 KB) matches a queued demo at another path, or one earlier in this scan,
 * unless the two are known to end differently (#1972).
 * A rescan of a queued path is never a copy, and a demo with no key can't be
 * checked, so it's kept.
 *
 * @returns {{ keep: object[], copies: { demo: object, sameAs: object }[] }}
 */
export function splitIdenticalCopies(queued, scanned) {
  const queuedPaths = new Set(queued.map((d) => d.path));
  const byKey = new Map();
  const remember = (d) => {
    if (d.file_key) byKey.set(d.file_key, [...(byKey.get(d.file_key) ?? []), d]);
  };
  queued.forEach(remember);
  const keep = [];
  const copies = [];
  scanned.forEach((demo) => {
    const original = demo.file_key ? byKey.get(demo.file_key)?.find((d) => !endsDiffer(d, demo)) : undefined;
    if (!queuedPaths.has(demo.path) && original && original.path !== demo.path) {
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
