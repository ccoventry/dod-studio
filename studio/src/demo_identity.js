// demo_identity.js
// What tells a demo's file from another: its key (`file_key`, the size and a
// hash of the first 64 KB) and how it ends (`file_tail`, a hash of the last
// 64 KB, #1972, or of what comes before the zeros a file ends in). A copy damaged after its start has the key and another end.
// The backend reads and compares them (native::moved_demos::KnownDemo); a row
// from a project saved before ends were has no `file_tail`, and goes by its
// key alone, or by whether the scan read a file cut off before its end
// (#2059). One damaged in its middle has both and holds something else: a scan
// that read two such files whole says what each holds (`file_full`, a hash of
// all of it, #1584), and only their rows have it.

import { pathKey } from './path_display.js';
import { scannedCutOff } from './repair_view.js';

/** A row as the backend's file checks take it. `path` is the file to look
 *  at, the row's own unless another is given. */
export function knownDemo(demo, path = demo.path) {
  return { path, file_key: demo.file_key || '', file_tail: demo.file_tail || undefined, cut_off: scannedCutOff(demo) };
}

/** A queued row as a scan takes it, to skip it while its file is unchanged.
 *  `outdated`: an older Studio scanned it, so it is read again whatever its
 *  file is. */
export function queuedDemo(demo, outdated) {
  return { ...knownDemo(demo), modified_unix_secs: demo.modified_unix_secs ?? undefined, outdated };
}

/** The queue's rows as a scan takes them. Of two rows for one file, either one
 *  that isn't current (`isCurrent(demo)`) has the file read. */
export function queuedDemos(demos, isCurrent) {
  const outdated = new Set(demos.filter((d) => !isCurrent(d)).map((d) => pathKey(d.path)));
  return demos.map((d) => queuedDemo(d, outdated.has(pathKey(d.path))));
}

/** Whether both demos' ends are known and differ: not one file, whatever
 *  their keys say. */
export function endsDiffer(a, b) {
  return Boolean(a.file_tail && b.file_tail && a.file_tail !== b.file_tail);
}

/** Whether both demos were read whole and hold something else. */
const insidesDiffer = (a, b) => Boolean(a.file_full && b.file_full && a.file_full !== b.file_full);

/** Whether two demos with one key are known not to be one file. */
export function filesDiffer(a, b) {
  return endsDiffer(a, b) || insidesDiffer(a, b);
}

/** Whether one of two demos is a damaged copy of the other and nothing says
 *  which: the same key, files that differ after it, and the scan read both
 *  without a fault, or both with one. */
export function eitherIsDamaged(a, b) {
  return Boolean(a.file_key) && a.file_key === b.file_key && filesDiffer(a, b) && !a.damage === !b.damage;
}

/** Notes on `demos` what the files hold that a scan read whole and found to
 *  differ (`ScanOutcome::differing`, `[{ path, other, path_holds, other_holds }]`). */
export function noteWhatTheyHold(demos, differing) {
  const holds = new Map((differing || []).flatMap((d) => [[pathKey(d.path), d.path_holds], [pathKey(d.other), d.other_holds]]));
  if (holds.size === 0) return;
  demos.forEach((demo) => {
    const held = holds.get(pathKey(demo.path));
    if (held) demo.file_full = held;
  });
}

/** Gives a demo scanned again what its file held, while it is the same file. A row from
 *  before ends were saved has none to compare. */
export function keepWhatItHeld(demo, previous) {
  const isSame = ['file_key', 'modified_unix_secs'].every((key) => (demo[key] ?? null) === (previous[key] ?? null)) && !endsDiffer(demo, previous);
  if (previous.file_full && !demo.file_full && isSame) demo.file_full = previous.file_full;
}

/**
 * Puts the ends a scan read for queued demos that had none saved, or an older
 * project's for a file that ends in zeros, on their rows
 * (`ScanOutcome::file_tails`). `asked` holds the rows as the scan was given
 * them (`queuedDemo`): one that left the queue, was pointed elsewhere or got
 * another end meanwhile is left as it is. Returns how many rows took one. The
 * project isn't marked unsaved for it, as the user changed nothing and an end
 * not saved is read again by the next scan, but Save writes them
 * (project_session.js's noteOwnChange).
 */
export function fillFileTails(demos, tails, asked) {
  const byPath = new Map((tails || []).map((t) => [t.path, t]));
  const endAsked = new Map(asked.map((d) => [d.path, d.file_tail]));
  let filled = 0;
  demos.forEach((demo) => {
    const known = byPath.get(demo.path);
    if (!known?.file_tail || demo.file_key !== known.file_key) return;
    if ((demo.file_tail || undefined) !== endAsked.get(demo.path)) return;
    demo.file_tail = known.file_tail;
    filled += 1;
  });
  return filled;
}
