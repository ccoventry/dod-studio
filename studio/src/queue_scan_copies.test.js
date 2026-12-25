import { describe, it, expect, vi, beforeEach } from 'vitest';

// A scan the user started leaves out demos that are copies of others
// (#1963); one that needs its rows (a split's pieces, a rescan) never does.
const h = vi.hoisted(() => ({ outcome: null, known: null, ends: [], logs: [] }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  scanDirectory: async (_id, _paths, known) => { h.known = known; return h.outcome; }, cancelScan: vi.fn(), logFrontendEvent: (line) => h.logs.push(line),
}));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./repair_status.js', () => ({ forgetRepairTry: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: (_job, line) => h.ends.push(line) }),
}));

import { createQueueScan } from './queue_scan.js';
import { refreshMapWarnings } from './map_warnings.js';
import { showToast } from './toast.js';
import { forgetRepairTry } from './repair_status.js';
import { demoOf } from './test_fixtures/recording_copies.js';

function make(queued, settleCopies) {
  const t = { demos: queued, selected: null, offerIdenticalCopies: vi.fn(), order: [], takeBack: vi.fn() };
  t.scan = createQueueScan({
    getDemos: () => t.demos,
    setSelectedDemoIdx: (i) => { t.selected = i; },
    getSelectedDemoIdx: () => t.selected,
    selectDemoAndRenderDetail: vi.fn(),
    updateDemoFooter: vi.fn(),
    markProjectDirty: () => t.order.push('mark'),
    noteSaved: () => { t.order.push('note'); return t.takeBack; },
    readScanWorkers: () => 1,
    offerIdenticalCopies: t.offerIdenticalCopies,
    persistAppSettings: vi.fn(),
    settleCopies: vi.fn((added, options) => settleCopies(t, added, options)),
  });
  return t;
}
const leaveOutAll = (keeper) => async (t, added) => {
  t.demos = t.demos.filter((d) => !added.includes(d));
  return { leftOut: added.map((demo) => ({ demo, keepers: [keeper] })), replaced: [] };
};

describe('a scan and copies of one recording', () => {
  beforeEach(() => {
    h.ends = [];
    h.logs = [];
    vi.clearAllMocks();
    vi.stubGlobal('document', { querySelector: () => null });
  });

  it('counts what it left out, and selects the copy that has the highlights', async () => {
    const [other, full, short] = [demoOf('other', [8]), demoOf('full', [1, 2]), demoOf('short', [1])];
    h.outcome = { demos: [short], unchanged: 0, copies: [], cancelled: false };
    const t = make([other, full], leaveOutAll(full));
    await t.scan.triggerAutoScan([short.path], { leaveOutCopies: true });
    expect(t.demos).toEqual([other, full]);
    expect(t.selected).toBe(1);
    expect(h.ends.at(-1)).toMatch(/1 .*(not added|left out|cop)/i);
    expect(refreshMapWarnings).toHaveBeenCalledWith([], '');
  });

  it('sends a row an older Studio scanned with no key, so its file is never a copy', async () => {
    const [now, old] = [demoOf('now', [1]), demoOf('old', [2])];
    delete old.no_camera_data;
    h.outcome = { demos: [], unchanged: 0, copies: [], cancelled: false };
    await make([now, old]).scan.triggerAutoScan([now.path, old.path], { leaveOutCopies: true });
    expect(h.known.map((k) => k.file_key)).toEqual([now.file_key, '']);
  });

  it('offers a picked copy of a row that was scanned again, or kept its old key, in that row\'s place', async () => {
    const [old, fresh, now] = [demoOf('old', [1]), demoOf('old', [1]), demoOf('now', [2])];
    const copy = (n, row, queued) => ({ path: `C:/new/${n}.dem`, same_as: row.path, queued });
    h.outcome = { demos: [fresh], unchanged: 1, copies: [copy('a', old, false), copy('b', now, true)], cancelled: false };
    const t = make([old, now]);
    await t.scan.triggerAutoScan([fresh.path, 'C:/new/a.dem', 'C:/new/b.dem'], { pickedFiles: true });
    const [[copies]] = t.offerIdenticalCopies.mock.calls;
    expect(copies.map((c) => [c.sameAs, c.queued])).toEqual([[fresh, true], [now, true]]);
    expect(t.demos).toEqual([fresh, now]);
    // Cancelled before the row's changed file was read: its old scan is of
    // another recording, so nothing is offered in its place.
    h.outcome = { demos: [], unchanged: 0, copies: [copy('a', old, false)], cancelled: true };
    const cancelled = make([old]);
    await cancelled.scan.triggerAutoScan([old.path, 'C:/new/a.dem'], { pickedFiles: true });
    expect(cancelled.offerIdenticalCopies.mock.calls.flatMap(([copies]) => copies)).toEqual([]);
  });

  it('counts no demo it left out as added before a cancel', async () => {
    const [full, short] = [demoOf('full', [1, 2]), demoOf('short', [1])];
    h.outcome = { demos: [short], unchanged: 0, copies: [], cancelled: true };
    await make([full], leaveOutAll(full)).scan.triggerAutoScan([short.path], { leaveOutCopies: true });
    const [text] = showToast.mock.calls.map(([line]) => line).filter((line) => line.startsWith('Scan cancelled'));
    expect(text).not.toMatch(/added before cancel/);
  });

  it('takes back its own unsaved mark with the look\'s, but never when a demo was scanned again', async () => {
    const takesBackOne = async (t, added, { takeBackMarks }) => { takeBackMarks(1); return leaveOutAll(t.demos[0])(t, added); };
    const [full, short] = [demoOf('full', [1, 2]), demoOf('short', [1])];
    h.outcome = { demos: [short], unchanged: 0, copies: [], cancelled: false };
    const t = make([full], takesBackOne);
    await t.scan.triggerAutoScan([short.path], { leaveOutCopies: true });
    expect(t.order).toEqual(['note', 'mark']);
    expect(t.takeBack.mock.calls).toEqual([[2]]);

    h.outcome = { demos: [demoOf('full', [1, 2]), short], unchanged: 0, copies: [], cancelled: false };
    const again = make([full], takesBackOne);
    await again.scan.triggerAutoScan([full.path, short.path], { leaveOutCopies: true });
    expect(again.takeBack).not.toHaveBeenCalled();
  });

  it('never looks for copies in a scan that needs its rows', async () => {
    const [full, short] = [demoOf('full', [1, 2]), demoOf('short', [1])];
    h.outcome = { demos: [short], unchanged: 0, copies: [], cancelled: false };
    const settle = vi.fn();
    const t = make([full], settle);
    await t.scan.triggerAutoScan([short.path]);
    expect(settle).not.toHaveBeenCalled();
    expect(t.demos).toEqual([full, short]);
  });

  it('never passes a demo scanned again as one added', async () => {
    const full = demoOf('full', [1, 2]);
    h.outcome = { demos: [demoOf('full', [1, 2])], unchanged: 0, copies: [], cancelled: false };
    const settle = vi.fn();
    await make([full], settle).scan.triggerAutoScan([full.path], { leaveOutCopies: true });
    expect(settle).not.toHaveBeenCalled();
  });

  it('a failed look leaves the rows in, and the scan succeeds', async () => {
    const short = demoOf('short', [1]);
    h.outcome = { demos: [short], unchanged: 0, copies: [], cancelled: false };
    const t = make([], async () => { throw new Error('no disk'); });
    await t.scan.triggerAutoScan([short.path], { leaveOutCopies: true });
    expect(t.demos).toEqual([short]);
    expect(h.logs.some((l) => l.includes('no disk'))).toBe(true);
    expect(h.ends[0]).toMatch(/1 demo added/);
  });

  it('offers no identical copy of a demo that was left out, and still offers one of a demo that stayed', async () => {
    const [full, short] = [demoOf('full', [1, 2]), demoOf('short', [1])];
    const copyOf = (d, queued) => ({ path: `D:\\x\\${d.name}`, same_as: d.path, queued });
    h.outcome = { demos: [short], unchanged: 0, copies: [copyOf(short, false), copyOf(full, true)], cancelled: false };
    const t = make([full], leaveOutAll(full));
    await t.scan.triggerAutoScan([short.path], { leaveOutCopies: true, pickedFiles: true });
    expect(t.offerIdenticalCopies).toHaveBeenCalledTimes(1);
    expect(t.offerIdenticalCopies.mock.calls[0][0].map((c) => c.sameAs)).toEqual([full]);
    expect(h.logs.some((l) => l.includes('1 identical copy of a demo'))).toBe(true);
  });

  it('forgets what a repair of each demo it read came to, added or read again, as the file may not be the one tried (#1974)', async () => {
    const [full, short] = [demoOf('full', [1, 2]), demoOf('short', [1])];
    h.outcome = { demos: [demoOf('full', [1, 2]), short], unchanged: 3, copies: [], cancelled: false };
    await make([full], async () => ({ leftOut: [], replaced: [] })).scan.triggerAutoScan([full.path, short.path]);
    expect(forgetRepairTry.mock.calls.map(([path]) => path)).toEqual([full.path, short.path]);
  });
});
