// backup_logic.js
// The Demo Auditor's Backups tab (#1331), the parts with no DOM: what each
// demo's row says, what there is to copy and whether it fits, the progress
// lines, and the rows after a copy or a compare. backup_pane.js draws them.
//
// A demo here is the backend's `ScannedDemo` (native::demo_backup), with
// `failed` added, what the last job couldn't do with it, and `different`, the
// matches that a full compare found to be another demo or a damaged copy.
import { STRINGS } from './strings.js';
import { gbOrMbText } from './byte_size.js';
import { shownPath } from './path_display.js';

const S = STRINGS.BACKUPS;

/// The order the states are listed in: what needs doing first.
const STATE_ORDER = ['missing', 'unreadable', 'doubt', 'size', 'ends', 'whole'];

/// A demo's state: `missing` and `unreadable` have no backup, `doubt` only a
/// file that may be the demo itself, `size` one matched by its size, `ends` one
/// matched by its size, start and end, and only `whole` one with every byte the
/// same, which alone is called backed up.
export function demoState(demo) {
  const copies = demo.copies.filter((c) => !c.may_be_demo);
  for (const likeness of ['whole', 'ends']) {
    if (copies.some((c) => c.likeness === likeness)) return likeness;
  }
  if (copies.length) return 'size';
  if (demo.copies.length) return 'doubt';
  return demo.unreadable ? 'unreadable' : 'missing';
}

/// What a row's state means, for its tooltip.
export function stateTitle(demo) {
  const state = demoState(demo);
  if (state !== 'whole') return S.STATE_TITLE[state];
  const at = demo.copies.find((c) => c.likeness === 'whole' && !c.may_be_demo).read_whole_at;
  return S.comparedWhole(at ? new Date(at * 1000).toLocaleDateString() : '');
}

/// The demos Back Up copies, in the order they were found: the ones with no
/// backup or none for sure, and with `sizeToo` those with only a size match.
export function demosToCopy(demos, sizeToo = false) {
  const states = ['missing', 'doubt', ...(sizeToo ? ['size'] : [])];
  return demos.filter((d) => states.includes(demoState(d)));
}

/// The demos Compare in Full compares, each with the copies it tries.
export function demosToCompare(demos) {
  return demos.filter((d) => demoState(d) === 'ends').map((d) => ({
    demo: d.path,
    copies: d.copies.filter((c) => c.likeness === 'ends' && !c.may_be_demo).map((c) => c.path),
  }));
}

/// The demos as the table lists them: by state, then as they were found.
export function listedDemos(demos) {
  const rank = (d) => STATE_ORDER.indexOf(demoState(d));
  return demos
    .map((demo, i) => ({ demo, i }))
    .sort((a, b) => rank(a.demo) - rank(b.demo) || a.i - b.i)
    .map(({ demo }) => demo);
}

const bytesOf = (demos) => demos.reduce((sum, d) => sum + d.size_bytes, 0);

/// The counts the status line and the footer show.
export function backupTotals(demos) {
  const count = (state) => demos.filter((d) => demoState(d) === state).length;
  return {
    total: demos.length,
    backedUp: count('whole'),
    looks: count('ends'),
    sizeOnly: count('size'),
    inDoubt: count('doubt'),
    missing: count('missing'),
    unreadable: count('unreadable'),
  };
}

/** The most folders or files the status line names of one kind. */
const NAMED = 3;

/// What `scan` could not look at, for the status line, so that a list with no
/// "Not backed up" in it doesn't read as if everything had been checked.
export function notCheckedLine(scan) {
  const named = (paths, line) => (paths.length
    ? line(paths.slice(0, NAMED).map(shownPath), Math.max(0, paths.length - NAMED))
    : '');
  const notConnected = [...scan.missing_folders, ...scan.missing_backups];
  return [
    notConnected.length ? S.notConnected(notConnected) : '',
    named(scan.left_out, S.leftOut),
    named(scan.unread_backups, S.unreadBackups),
  ].filter(Boolean).join(' ');
}

/// The backup folders the check looked in that `states` say are gone now.
export function goneSince(scan, states) {
  const gone = states.filter((s) => !s.exists && !scan.missing_backups.includes(s.path));
  return gone.map((s) => s.path);
}

/// How much `toCopy` (demosToCopy) is and whether it fits in the folder
/// whose state is `target`, or '' when there is nothing to copy. `free_bytes`
/// is null when unknown, as on a network share; `kept_free_bytes` of it stay
/// free.
export function roomLine(toCopy, target) {
  if (!toCopy.length || !target) return '';
  const bytes = bytesOf(toCopy);
  const size = gbOrMbText(bytes);
  const free = target.free_bytes;
  if (free === null || free === undefined) return S.toCopy(size, '');
  const kept = target.kept_free_bytes ?? 0;
  return bytes + kept > free
    ? S.noRoomForAll(size, gbOrMbText(free), gbOrMbText(kept))
    : S.toCopy(size, gbOrMbText(free));
}

/// What to ask before copying `toCopy`, or '' when the click is answer enough:
/// a download from the cloud, or backup folders the check didn't look in
/// (`notLookedIn`), connected since or not.
export function copyQuestion(toCopy, notLookedIn) {
  const inCloud = toCopy.filter((d) => d.in_cloud);
  const reasons = [];
  if (inCloud.length) reasons.push(S.confirmCloud(inCloud.length, gbOrMbText(bytesOf(inCloud))));
  if (notLookedIn.length) reasons.push(S.confirmNotLookedIn(notLookedIn));
  return reasons.length ? [...reasons, S.CONFIRM_QUESTION].join(' ') : '';
}

/// `demo_backup_scan_progress` → the bar and its line. How many folders there
/// are isn't known while they are listed, so the bar slides until then.
export function scanProgressView(p) {
  if (!p) return { indeterminate: true, text: S.STARTING_CHECK };
  if (!p.total) return { indeterminate: true, text: S.listing(p.folders) };
  const done = Math.min(p.done, p.total);
  return { pct: (done / p.total) * 100, text: S.comparing(done, p.total) };
}

/// `demo_backup_copy_progress` → the bar and its line.
export function copyProgressView(p) {
  if (!p) return { pct: 0, text: S.STARTING_COPY };
  const pct = p.total_bytes ? (p.done_bytes / p.total_bytes) * 100 : 0;
  if (p.step === 'comparing') return { pct, text: S.comparingOne(p.demo, p.demos) };
  const line = p.step === 'checking' ? S.checking : S.copying;
  return { pct, text: line(p.demo, p.demos, gbOrMbText(p.done_bytes), gbOrMbText(p.total_bytes)) };
}

/// `demo_backup_compare_progress` → the bar and its line.
export function compareProgressView(p) {
  if (!p) return { pct: 0, text: S.STARTING_COMPARE };
  const pct = p.total_bytes ? (p.done_bytes / p.total_bytes) * 100 : 0;
  return { pct, text: S.comparingWhole(p.demo, p.demos, gbOrMbText(p.done_bytes), gbOrMbText(p.total_bytes)) };
}

/** When a job that ended at `now` (ms) read a file, as `read_whole_at` has it. */
const secondsOf = (now) => Math.floor(now / 1000);

/// The demos after a compare job, ended at `now` (ms): a copy with every byte
/// the same counts as whole, one that differs is no copy any more.
export function afterCompare(demos, report, now = Date.now()) {
  const failures = new Map(report.failed.map((f) => [f.path, f.why]));
  return demos.map((demo) => {
    const compared = new Map(report.compared.filter((c) => c.demo === demo.path).map((c) => [c.copy, c.same]));
    const failed = failures.has(demo.path) ? S.notCompared(failures.get(demo.path)) : demo.failed;
    if (!compared.size) return { ...demo, failed };
    const copies = demo.copies
      .filter((c) => compared.get(c.path) !== false)
      .map((c) => (compared.get(c.path) ? { ...c, likeness: 'whole', read_whole_at: secondsOf(now) } : c));
    const different = [...compared].filter(([, same]) => !same).map(([path]) => path);
    return { ...demo, failed, copies, different: [...(demo.different ?? []), ...different] };
  });
}

/// The status line of a finished compare job.
export function compareResultLine(report, elapsed) {
  if (report.cancelled) return S.COMPARE_CANCELLED;
  const same = report.compared.filter((c) => c.same).length;
  return S.comparedAll({
    same, different: report.compared.length - same, failed: report.failed.length, elapsed,
  });
}

/// The demos after a copy job, ended at `now` (ms): each copied one has its
/// copy, each failed one says why.
export function afterCopy(demos, report, now = Date.now()) {
  const copies = new Map(report.copied.map((c) => [c.from, c.to]));
  const failures = new Map(report.failed.map((f) => [f.path, f.why]));
  return demos.map((demo) => {
    const to = copies.get(demo.path);
    if (to) {
      const copy = { path: to, likeness: 'whole', read_whole_at: secondsOf(now), may_be_demo: false };
      return { ...demo, in_cloud: false, failed: '', copies: [copy, ...demo.copies] };
    }
    return failures.has(demo.path) ? { ...demo, failed: S.notCopied(failures.get(demo.path)) } : demo;
  });
}

/// The status line of a finished copy job.
export function copyResultLine(report, elapsed) {
  const made = report.copied.filter((c) => c.made).length;
  if (report.stopped) return S.copyStopped(report.stopped, made);
  if (report.cancelled) return S.copyCancelled(made);
  return S.copied({
    made, already: report.copied.length - made, failed: report.failed.length, elapsed,
  });
}

/// The backup folder Back Up copies to: the picked one while it is connected,
/// else the first that is. `states` are `demo_backup_folders`' answers.
export function targetFolder(states, picked) {
  const connected = states.filter((s) => s.exists);
  return connected.find((s) => s.path === picked) ?? connected[0] ?? null;
}
