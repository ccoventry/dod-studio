// backup_logic.js
// The Demo Auditor's Backups tab (#1331), the parts with no DOM: what each
// demo's row says, what there is to copy and whether it fits, the progress
// lines, and the rows after a copy or a compare. backup_pane.js draws them.
//
// A demo here is the backend's `ScannedDemo` (native::demo_backup), with
// `failed` added, what the last job couldn't do with it.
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
/// One that went bad (`went_bad`) isn't what its copies are, so it has none.
export function demoState(demo) {
  if (demo.went_bad) return 'missing';
  const copies = demo.copies.filter((c) => !c.may_be_demo);
  for (const likeness of ['whole', 'ends']) {
    if (copies.some((c) => c.likeness === likeness)) return likeness;
  }
  if (copies.length) return 'size';
  if (demo.copies.length) return 'doubt';
  return demo.unreadable ? 'unreadable' : 'missing';
}

/** The copies that make a demo backed up. */
const sureCopies = (demo) => demo.copies.filter((c) => c.likeness === 'whole' && !c.may_be_demo);

/// The day up to which a backed up demo and a copy are known to be the same, the
/// latest of several copies; '' when that isn't known, or it isn't backed up.
export function lastReadOn(demo) {
  if (demoState(demo) !== 'whole') return '';
  const at = Math.max(0, ...sureCopies(demo).map((c) => c.read_whole_at ?? 0));
  return at ? new Date(at * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' }) : '';
}

/// What a row's state means, for its tooltip.
export function stateTitle(demo) {
  const state = demoState(demo);
  if (demo.went_bad) return S.WENT_BAD_TITLE;
  return state === 'whole' ? S.comparedWhole(lastReadOn(demo)) : S.STATE_TITLE[state];
}

/// What to say of a demo that went bad where no line of a copy does, or ''.
export function wentBadNote(demo) {
  return demo.went_bad && !hasGoodCopy(demo) ? S.DEMO_WENT_BAD : '';
}

/** Whether a file was found that holds what a demo did before that went bad. */
const hasGoodCopy = (demo) => (demo.no_backup ?? []).some((c) => c.is_good);

/** Whether one is in the backup folders. */
const hasGoodBackup = (demo) => (demo.no_backup ?? []).some((c) => c.is_good && !c.is_elsewhere);

/// A demo's state by its copies alone: one that went bad can be repaired by now.
const stateOfCopies = (demo) => demoState({ ...demo, went_bad: false });

/// The demos Back Up copies, in the order they were found: the ones with no
/// backup or none for sure, and with `sizeToo` those with only a size match. Not
/// one that went bad and has a good copy there, or one to compare it with: beside its
/// own damaged copy it would look backed up. With none, that is all there is of
/// it, and copyQuestion asks.
export function demosToCopy(demos, sizeToo = false) {
  const states = ['missing', 'doubt', ...(sizeToo ? ['size'] : [])];
  return demos.filter((d) => states.includes(stateOfCopies(d)) && !(d.went_bad && hasGoodBackup(d)));
}

/// The demos Compare in Full compares, each with the copies it tries: the ones
/// that look backed up, and those that went bad and may be repaired by now.
export function demosToCompare(demos) {
  return demos.filter((d) => stateOfCopies(d) === 'ends').map((d) => ({
    demo: d.path,
    copies: d.copies.filter((c) => c.likeness === 'ends' && !c.may_be_demo).map((c) => c.path),
  }));
}

/// The demos with a sure copy, and those that went bad with a good one in the
/// backup folders, each with all the copies that Read Backups Again reads: those,
/// any that only looks like one, which Compare in Full leaves alone beside a sure
/// one, and any that was no good, which may be repaired by now.
export function demosToReadAgain(demos) {
  return demos.filter((d) => (d.went_bad ? hasGoodBackup(d) : sureCopies(d).length)).map((d) => ({
    demo: d.path,
    // The good copy of one that went bad is among both.
    copies: [...new Set([
      ...d.copies.filter((c) => c.likeness !== 'size_only' && !c.may_be_demo),
      ...(d.no_backup ?? []).filter((c) => c.found !== 'the_demo' && !c.is_elsewhere),
    ].map((c) => c.path))],
  }));
}

/// The backups that Read Backups Again reads, each once: alike demos share theirs.
export function countToReadAgain(demos) {
  return new Set(demosToReadAgain(demos).flatMap((d) => d.copies)).size;
}

/// The demos as the table lists them: the ones that went bad, the others by
/// state, then as they were found.
export function listedDemos(demos) {
  const rank = (d) => (d.went_bad ? -1 : STATE_ORDER.indexOf(demoState(d)));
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
    wentBad: demos.filter((d) => d.went_bad).length,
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
/// a download from the cloud, a demo that went bad, or backup folders the check didn't look in
/// (`notLookedIn`), connected since or not.
export function copyQuestion(toCopy, notLookedIn) {
  const inCloud = toCopy.filter((d) => d.in_cloud);
  const reasons = [];
  if (inCloud.length) reasons.push(S.confirmCloud(inCloud.length, gbOrMbText(bytesOf(inCloud))));
  const wentBad = toCopy.filter((d) => d.went_bad).length;
  if (wentBad) reasons.push(S.confirmWentBad(wentBad));
  const goodElsewhere = toCopy.filter((d) => d.went_bad && hasGoodCopy(d)).length;
  if (goodElsewhere) reasons.push(S.confirmGoodElsewhere(goodElsewhere));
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

/// `demo_backup_compare_progress` → the bar and its line, as compareResultLine.
export function compareProgressView(p, again = false) {
  if (!p) return { pct: 0, text: S.STARTING_COMPARE };
  const pct = p.total_bytes ? (p.done_bytes / p.total_bytes) * 100 : 0;
  const line = again ? S.readingAgain : S.comparingWhole;
  return { pct, text: line(p.demo, p.demos, gbOrMbText(p.done_bytes), gbOrMbText(p.total_bytes)) };
}

/** Whether a file at `path` is none of the `demo`'s copies the check found. */
const isElsewhere = (demo, path) => ![...demo.copies, ...(demo.no_backup ?? []).filter((c) => !c.is_elsewhere)].some((c) => c.path === path);

/** What was `found` of a copy that is no backup of its demo. */
const NO_BACKUP = ['different', 'unreadable', 'the_demo', 'demo_went_bad'];

/** What was `found` of a copy whose demo is the damaged one of the two. */
const WENT_BAD = 'demo_went_bad';

/// The demos after a compare job: a copy with every byte the same counts as
/// whole and comes first, one that may be the demo is in doubt, and one that is
/// no backup is taken off, with its reason. A demo that went bad says so
/// (`went_bad`) until it has a copy that is the same. A copy that `changed`
/// only looks right to a demo that wasn't compared with it since.
export function afterCompare(demos, report) {
  const failures = new Map();
  report.failed.forEach((f) => failures.set(f.path, [...(failures.get(f.path) ?? []), f.why]));
  const byDemo = new Map();
  report.compared.forEach((c) => byDemo.set(c.demo, [...(byDemo.get(c.demo) ?? []), c]));
  const inCloud = new Set(report.in_cloud);
  const wentBad = new Set(report.went_bad);
  const repaired = new Set(report.repaired ?? []);
  const changed = new Set(report.changed ?? []);
  const inDoubt = (copy) => copy.likeness === 'whole' && changed.has(copy.path);
  const known = (copy) => (inDoubt(copy) ? { ...copy, likeness: 'ends', read_whole_at: null } : copy);
  return demos.map((before) => {
    const isNoLonger = (c) => c.is_good && (changed.has(c.path) || wentBad.has(c.path));
    const demo = {
      ...before,
      copies: before.copies.map(known),
      no_backup: (before.no_backup ?? []).filter((c) => !isNoLonger(c)),
    };
    const compared = byDemo.get(demo.path) ?? [];
    const has = (found) => compared.some((c) => c.found === found);
    const isRepaired = (has('same') || repaired.has(demo.path)) && !wentBad.has(demo.path);
    const went_bad = !isRepaired && (demo.went_bad || wentBad.has(demo.path));
    const failed = failures.has(demo.path) ? S.notCompared(failures.get(demo.path).join(' ')) : demo.failed;
    if (!compared.length) return { ...demo, went_bad, failed, copies: sureFirst(demo.copies) };
    const found = new Map(compared.map((c) => [c.copy, c]));
    const copies = demo.copies.map((copy) => compareResult(copy, found.get(copy.path))).filter(Boolean);
    const isNew = (c) => c.found === 'same' && !demo.copies.some((copy) => copy.path === c.copy);
    copies.push(...compared.filter(isNew).map((c) => wholeCopy(c.copy, c.read_whole_at)));
    const no_backup = [
      ...demo.no_backup.filter((c) => !found.has(c.path) && (went_bad || !c.is_good)),
      ...compared.filter((c) => NO_BACKUP.includes(c.found)).map((c) => ({ path: c.copy, why: c.why, found: c.found, is_good: c.found === WENT_BAD, is_elsewhere: isElsewhere(before, c.copy) })),
    ];
    return {
      ...demo, in_cloud: demo.in_cloud || inCloud.has(demo.path), went_bad, failed, copies: sureFirst(copies), no_backup,
    };
  });
}

/// The demos after a compare job: as the check that ended it found them, with
/// what only the job says of them. A job without one goes by its own finds.
export function afterCompareJob(demos, report) {
  const rows = afterCompare(demos, report);
  if (!report.checked) return rows;
  const byPath = new Map(rows.map((row) => [row.path, row]));
  return report.checked.demos.map((demo) => {
    const row = byPath.get(demo.path);
    if (!row) return demo;
    const has = (list, path) => list.some((c) => c.path === path);
    // The check doesn't know why a file couldn't be read; one that an alike
    // demo's turn did read counts.
    const only = {
      unreadable: (c) => !has(demo.copies.filter((copy) => copy.likeness === 'whole'), c.path),
      the_demo: () => true,
    };
    const told = (row.no_backup ?? []).filter((c) => only[c.found]?.(c));
    const isTold = (copy) => has(told, copy.path);
    const mayBeDemo = (copy) => row.copies.some((c) => c.path === copy.path && c.may_be_demo);
    const left = demo.copies.filter((copy) => !isTold(copy));
    return {
      ...demo,
      in_cloud: demo.in_cloud || report.in_cloud.includes(demo.path),
      failed: row.failed,
      copies: left.map((copy) => (mayBeDemo(copy) ? { ...copy, may_be_demo: true } : copy)),
      no_backup: [...demo.no_backup.filter((copy) => !isTold(copy)), ...told],
    };
  });
}

const sureFirst = (copies) => copies.toSorted((a, b) => (b.likeness === 'whole') - (a.likeness === 'whole'));

/** A copy at `path` with every byte the same, all of it read at `read_whole_at`. */
const wholeCopy = (path, read_whole_at) => ({ path, likeness: 'whole', read_whole_at, may_be_demo: false });

/** `copy` after the compare that `result` is of, or null when it is no backup. */
function compareResult(copy, result) {
  if (!result) return copy;
  if (NO_BACKUP.includes(result.found)) return null;
  if (result.found === 'same') return { ...copy, likeness: 'whole', read_whole_at: result.read_whole_at };
  return result.found === 'may_be_demo' ? { ...copy, may_be_demo: true } : copy;
}

/// The status line of a finished compare job, or with `again` of one that read
/// the backups again; alike demos share theirs, so that counts each path once.
export function compareResultLine(report, elapsed, again = false) {
  const lines = again ? againEnd(report, elapsed) : [compareEnd(report, elapsed)];
  if (report.not_saved) lines.push(S.COMPARE_NOT_SAVED);
  // Null, not missing: the check that ends a job didn't get to its end.
  else if (report.checked === null && !report.cancelled && !report.stopped) lines.push(S.NOT_CHECKED_AGAIN);
  return lines.join(' ');
}

function compareEnd(report, elapsed) {
  if (report.stopped) return S.compareStopped(report.stopped);
  if (report.cancelled) return S.COMPARE_CANCELLED;
  const count = (found) => report.compared.filter((c) => found.includes(c.found)).length;
  const demosOf = (list) => new Set(list).size;
  // Its copy can be of the damaged file.
  const wentBad = new Set(report.went_bad ?? []);
  const same = demosOf(report.compared.filter((c) => c.found === 'same' && !wentBad.has(c.demo)).map((c) => c.demo));
  const noBackup = count(NO_BACKUP.filter((found) => found !== WENT_BAD));
  const failed = demosOf(report.failed.map((f) => f.path));
  return S.comparedAll({ same, wentBad: wentBad.size, noBackup, inDoubt: count(['may_be_demo']), failed, elapsed });
}

/** The lines of a job that read the backups again. What it found bad is in them
 *  also when it ended early. */
function againEnd(report, elapsed) {
  // One can be the same as a demo that went bad.
  const isOfBad = (c) => c.found === 'same' && (report.went_bad ?? []).includes(c.demo);
  const copies = (found) => new Set(report.compared.filter((c) => found.includes(c.found) && !isOfBad(c)).map((c) => c.copy)).size;
  const bad = { wentBad: (report.went_bad ?? []).length, noBackup: copies(NO_BACKUP.filter((found) => found !== WENT_BAD)) };
  const endedEarly = report.stopped ? S.againStopped(report.stopped) : report.cancelled && S.AGAIN_CANCELLED;
  const lines = endedEarly
    ? [endedEarly, S.againBad(bad)]
    : [S.readAgainAll({ ...bad, same: copies(['same']), inDoubt: copies(['may_be_demo']), failed: report.failed.length, elapsed })];
  if (report.from_memory) lines.push(S.fromMemory(report.from_memory));
  return lines.filter(Boolean);
}

/// What a row says beside one of its copies: how sure it is, where that isn't
/// what the row's own state says of it. A demo that went bad has its own line.
export function copyNote(demo, copy) {
  if (demo.went_bad) return '';
  const own = copyState(copy);
  return own === demoState(demo) ? '' : S.COPY_NOTE[own] ?? '';
}

const copyState = (copy) => (copy.may_be_demo ? 'doubt' : { size_only: 'size' }[copy.likeness] ?? copy.likeness);

/// The demos after a copy job, ended at `now` (ms): each copied one has its
/// copy, each failed one says why, and one that the job found to be another than
/// it was says so: that is what its copy is of. One that went bad before does
/// until a job found it repaired.
export function afterCopy(demos, report, now = Date.now()) {
  const copies = new Map(report.copied.map((c) => [c.from, c.to]));
  const failures = new Map(report.failed.map((f) => [f.path, f.why]));
  const wentBad = new Set(report.went_bad);
  const repaired = new Set(report.repaired ?? []);
  return demos.map((demo) => {
    const to = copies.get(demo.path);
    if (to) {
      const went_bad = wentBad.has(demo.path) || (demo.went_bad && !repaired.has(demo.path));
      const no_backup = (demo.no_backup ?? []).filter((c) => went_bad || !c.is_good);
      return { ...demo, in_cloud: false, went_bad, no_backup, failed: '', copies: [wholeCopy(to, Math.floor(now / 1000)), ...demo.copies] };
    }
    return failures.has(demo.path) ? { ...demo, failed: S.notCopied(failures.get(demo.path)) } : demo;
  });
}

/// The status line of a finished copy job.
export function copyResultLine(report, elapsed) {
  const made = report.copied.filter((c) => c.made).length;
  const wentBad = (report.went_bad ?? []).length;
  const bad = S.againBad({ wentBad, noBackup: 0 });
  if (report.stopped) return [S.copyStopped(report.stopped, made), bad].filter(Boolean).join(' ');
  if (report.cancelled) return [S.copyCancelled(made), bad].filter(Boolean).join(' ');
  return S.copied({
    made, already: report.copied.length - made, wentBad, failed: report.failed.length, elapsed,
  });
}

/// The backup folder Back Up copies to: the picked one while it is connected,
/// else the first that is. `states` are `demo_backup_folders`' answers.
export function targetFolder(states, picked) {
  const connected = states.filter((s) => s.exists);
  return connected.find((s) => s.path === picked) ?? connected[0] ?? null;
}
