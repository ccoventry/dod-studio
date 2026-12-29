// backup_logic.js
// The Demo Auditor's Backups tab (#1331), the parts with no DOM: what each
// demo's row says, what there is to copy and whether it fits, the progress
// lines, and the rows after a copy. backup_pane.js draws them.
//
// A demo here is the backend's `ScannedDemo` (native::demo_backup), with
// `failed` added: why the last Back Up couldn't copy it.
import { STRINGS } from './strings.js';
import { gbOrMbText } from './byte_size.js';

const S = STRINGS.BACKUPS;

/// The order the states are listed in: what needs doing first.
const STATE_ORDER = ['missing', 'unreadable', 'size', 'contents'];

/// A demo's state: `missing` and `unreadable` have no backup, `size` only one
/// matched by its size, `contents` a sure one.
export function demoState(demo) {
  if (demo.copies.some((c) => !c.size_only)) return 'contents';
  if (demo.copies.length) return 'size';
  return demo.unreadable ? 'unreadable' : 'missing';
}

/// The demos Back Up copies, in the order they were found.
export function demosToCopy(demos) {
  return demos.filter((d) => demoState(d) === 'missing');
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
  const sizeOnly = count('size');
  return {
    total: demos.length,
    backedUp: count('contents') + sizeOnly,
    sizeOnly,
    missing: count('missing'),
    unreadable: count('unreadable'),
  };
}

/// What Back Up would copy to the folder whose state is `target`, in a line,
/// or '' when there is nothing to copy. `free_bytes` is null when unknown.
export function roomLine(demos, target) {
  const missing = demosToCopy(demos);
  if (!missing.length || !target) return '';
  const bytes = bytesOf(missing);
  const size = gbOrMbText(bytes);
  const free = target.free_bytes;
  if (free === null || free === undefined) return S.toCopy(size, '');
  return bytes > free ? S.noRoomForAll(size, gbOrMbText(free)) : S.toCopy(size, gbOrMbText(free));
}

/// What to ask before copying `demos`, or '' when the click is answer enough:
/// a download from the cloud, or a backup folder nobody looked in.
export function copyQuestion(demos, notConnected) {
  const inCloud = demosToCopy(demos).filter((d) => d.in_cloud);
  const reasons = [];
  if (inCloud.length) reasons.push(S.confirmCloud(inCloud.length, gbOrMbText(bytesOf(inCloud))));
  if (notConnected.length) reasons.push(S.confirmNotConnected(notConnected));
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

/// The demos after a copy job: each copied one has its copy, each failed one
/// says why.
export function afterCopy(demos, report) {
  const copies = new Map(report.copied.map((c) => [c.from, c.to]));
  const failures = new Map(report.failed.map((f) => [f.path, f.why]));
  return demos.map((demo) => {
    const to = copies.get(demo.path);
    if (to) {
      return { ...demo, in_cloud: false, failed: '', copies: [...demo.copies, { path: to, size_only: false }] };
    }
    return failures.has(demo.path) ? { ...demo, failed: failures.get(demo.path) } : demo;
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
