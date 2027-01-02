import { describe, it, expect, vi, beforeEach } from 'vitest';

// A scan the user started leaves out demos that are copies of others
// (#1963); one that needs its rows (a split's pieces, a rescan) never does.
const h = vi.hoisted(() => ({ outcome: null, known: null, ends: [], logs: [], shown: [] }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  scanDirectory: async (_id, _paths, known) => { h.known = known; return h.outcome; }, cancelScan: vi.fn(), logFrontendEvent: (line) => h.logs.push(line),
}));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn(), shownDemos: () => h.shown }));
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

function make(queued, settleCopies, draw = vi.fn()) {
  const t = { demos: queued, selected: null, offerIdenticalCopies: vi.fn(), order: [], takeBack: vi.fn() };
  t.scan = createQueueScan({
    getDemos: () => t.demos,
    setSelectedDemoIdx: (i) => { t.selected = i; },
    getSelectedDemoIdx: () => t.selected,
    selectDemoAndRenderDetail: draw,
    updateDemoFooter: vi.fn(),
    markProjectDirty: () => t.order.push('mark'),
    noteSaved: () => { t.order.push('note'); return t.takeBack; },
    noteOwnChange: () => t.order.push('own'),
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

  it('settles what it adds the way its caller says, and takes none of it for a copy of the demo it is besides (#1584)', async () => {
    const stick = demoOf('stick', [1], { file_key: '200-same', file_tail: 'end' });
    const whole = demoOf('whole', [1, 2], { file_key: '200-same', file_tail: 'end' });
    const other = demoOf('other', [8]);
    h.outcome = { demos: [whole], unchanged: 0, copies: [], cancelled: false };
    const t = make([other, stick], leaveOutAll(stick));
    const settle = vi.fn(async () => ({ leftOut: [], replaced: [{ demo: stick, keepers: [whole] }] }));
    await t.scan.triggerAutoScan([whole.path], { besides: stick, settle });
    expect(h.known.map((d) => d.path)).toEqual([other.path]);
    expect(settle).toHaveBeenCalledWith([whole], { takeBackMarks: expect.any(Function), cancelled: false, copies: [] });
    // Its caller says how it went.
    expect(showToast).not.toHaveBeenCalled();
    expect(t.demos).toEqual([other, stick, whole]);
    // Any other scan of it still skips it as the same file.
    const plain = make([other, stick], leaveOutAll(stick));
    await plain.scan.triggerAutoScan([whole.path], { settle });
    expect(plain.demos).toEqual([other, stick]);
  });

  it('tells the settler of a cancel, says nothing of its own, and leaves open what was when both demos are gone', async () => {
    const [first, reading, stick, whole] = [demoOf('first', [7]), demoOf('reading', [8]), demoOf('stick', [1]), demoOf('whole', [1, 2])];
    h.outcome = { demos: [whole], unchanged: 0, copies: [], cancelled: true };
    const t = make([first, reading, stick]);
    t.selected = 1;
    const settle = vi.fn(async (added) => {
      t.demos = [first, reading];
      return { leftOut: added.map((demo) => ({ demo, keepers: [stick] })), replaced: [] };
    });
    await t.scan.triggerAutoScan([whole.path], { besides: stick, settle });
    expect(settle.mock.calls[0][1].cancelled).toBe(true);
    expect(showToast).not.toHaveBeenCalled();
    expect(t.selected).toBe(1);
  });

  it('draws the open demo again before the copies are settled, when it or its group was scanned, so work done meanwhile is kept', async () => {
    const [open, part, added] = [demoOf('open', [1]), demoOf('part', [3]), demoOf('added', [8])];
    const other = demoOf('other', [5]);
    const drawnBefore = async (shown, scanned) => {
      const drawn = [];
      let before;
      h.shown = shown;
      h.outcome = { demos: [...scanned.map((d) => ({ ...d })), added], unchanged: 0, copies: [], cancelled: false };
      const t = make([open, part, other], async () => { before = drawn.length; return { leftOut: [], replaced: [] }; }, (...args) => drawn.push(args));
      t.selected = 0;
      await t.scan.triggerAutoScan([added.path], { leaveOutCopies: true });
      h.shown = [];
      return before;
    };
    expect(await drawnBefore([open], [open])).toBe(1);
    expect(await drawnBefore([open, part], [part])).toBe(1);
    // A draw takes the caret out of a note being typed, so not for another demo.
    expect(await drawnBefore([open], [other])).toBe(0);
    expect(await drawnBefore([open], [])).toBe(0);
  });

  it('leaves the open demo open when asked to, and else opens the first it added', async () => {
    const [first, reading, added] = [demoOf('first', [7]), demoOf('reading', [8]), demoOf('added', [1])];
    for (const [staysOpen, selected] of [[true, 1], [false, 2]]) {
      h.outcome = { demos: [added], unchanged: 0, copies: [], cancelled: false };
      const t = make([first, reading], async () => ({ leftOut: [], replaced: [] }));
      t.selected = 1;
      await t.scan.triggerAutoScan([added.path], { leaveOutCopies: true, staysOpen });
      expect(t.selected).toBe(selected);
    }
    // One opened while the copies are settled is the open one by then.
    h.outcome = { demos: [added], unchanged: 0, copies: [], cancelled: false };
    const t = make([first, reading], async (app) => { app.selected = 0; return { leftOut: [], replaced: [] }; });
    t.selected = 1;
    await t.scan.triggerAutoScan([added.path], { leaveOutCopies: true, staysOpen: true });
    expect(t.selected).toBe(0);
    // One whose place the added demo takes hands it on.
    const taken = make([first, reading], async (app) => {
      app.demos = [first, added];
      app.selected = 0;
      return { leftOut: [], replaced: [{ demo: reading, keepers: [added] }] };
    });
    taken.selected = 1;
    await taken.scan.triggerAutoScan([added.path], { leaveOutCopies: true, staysOpen: true });
    expect(taken.selected).toBe(1);
  });

  it('tells the settler too when nothing could be read, and leaves open what was', async () => {
    const [first, reading] = [demoOf('first', [7]), demoOf('reading', [8])];
    for (const cancelled of [true, false]) {
      h.outcome = { demos: [], unchanged: 0, copies: [], cancelled };
      const t = make([first, reading]);
      t.selected = 1;
      const settle = vi.fn(async () => ({ leftOut: [], replaced: [] }));
      await t.scan.triggerAutoScan(['E:/whole.dem'], { besides: reading, settle });
      expect(settle).toHaveBeenCalledWith([], { takeBackMarks: expect.any(Function), cancelled, copies: [] });
      expect(t.selected).toBe(1);
    }
  });

  it('tells the settler which row the file is a copy of', async () => {
    const [stick, away] = [demoOf('stick', [1]), demoOf('away', [1, 2])];
    h.outcome = { demos: [], unchanged: 1, copies: [{ path: 'E:/whole.dem', same_as: away.path, queued: true }], cancelled: false };
    const t = make([stick, away]);
    const settle = vi.fn(async () => ({ leftOut: [], replaced: [] }));
    await t.scan.triggerAutoScan(['E:/whole.dem'], { besides: stick, settle });
    expect(settle.mock.calls[0][1].copies).toEqual([{ demo: { path: 'E:/whole.dem', name: 'whole.dem' }, sameAs: away, queued: true }]);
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

  it('names apart a copy whose row left the queue while the scan ran (#2444)', async () => {
    const [other, now] = [demoOf('other', [8]), demoOf('now', [2])];
    const copy = (n, path) => ({ path: `C:/new/${n}.dem`, same_as: path, queued: true });
    h.outcome = { demos: [], unchanged: 0, copies: [copy('a', 'C:/demos/gone.dem'), copy('b', now.path)], cancelled: false };
    const { copies, copiesGone } = await make([other, now]).scan.scanFor(['C:/new/a.dem', 'C:/new/b.dem'], { pickedFiles: true });
    expect(copies.map((c) => c.sameAs)).toEqual([now]);
    expect(copiesGone).toEqual([{ demo: { path: 'C:/new/a.dem', name: 'a.dem' }, sameAs: { path: 'C:/demos/gone.dem', name: 'gone.dem' } }]);
  });

  // A row with no end saved is left for the page to compare.
  it('offers a copy of a picked file that is itself a copy of a row for that row', async () => {
    const row = demoOf('match', [1], { file_key: '200-same' });
    const first = demoOf('match copy', [1], { file_key: '200-same', file_tail: 'end' });
    const second = 'C:/new/match copy (2).dem';
    h.outcome = { demos: [first], unchanged: 0, copies: [{ path: second, same_as: first.path, queued: false }], cancelled: false };
    const { copies, copiesGone } = await make([row]).scan.scanFor([first.path, second], { pickedFiles: true });
    expect(copies.map((c) => [c.demo.path, c.sameAs, c.queued])).toEqual([[first.path, row, true], [second, row, true]]);
    expect(copiesGone).toEqual([]);
    expect(showToast.mock.calls.flat().join()).not.toContain('Not added');
  });

  it("says a file was left out as a copy of one that couldn't be read, but not after a cancel or in a swap", async () => {
    const [other, swapped] = [demoOf('other', [8]), demoOf('swapped', [1])];
    const said = async (cancelled, options, names = ['match']) => {
      showToast.mockClear();
      h.outcome = { demos: [], unchanged: 0, copies: names.map((name) => ({ path: `C:/new/${name} copy.dem`, same_as: `C:/new/${name}.dem`, queued: false })), cancelled };
      await make([other, swapped]).scan.scanFor(['C:/new'], options);
      return showToast.mock.calls.map(([text]) => text).filter((text) => text.startsWith('Not added'));
    };
    expect(await said(false, {})).toEqual([
      "Not added: match copy.dem (looks like a copy of match.dem). The other file couldn't be read or has left the queue, so add this one on its own.",
    ]);
    expect(await said(false, {}, ['a', 'b'])).toEqual([
      "Not added: a copy.dem (looks like a copy of a.dem), b copy.dem (looks like a copy of b.dem). The other files couldn't be read or have left the queue, so add these on their own.",
    ]);
    // Two copies of one file.
    h.outcome = { demos: [], unchanged: 0, copies: ['a', 'b'].map((n) => ({ path: `C:/new/${n}.dem`, same_as: 'C:/new/match.dem', queued: false })), cancelled: false };
    await make([other]).scan.scanFor(['C:/new']);
    expect(showToast.mock.lastCall[0]).toContain("The other file couldn't be read or has left the queue, so add these on their own.");
    expect(await said(true, {})).toEqual([]);
    expect(await said(false, { besides: swapped })).toEqual([]);
  });

  // A repaired connection stall (#2297) has its original's size, start and
  // end, and the original's row waits in the queue for it (#1735).
  it('never takes a demo scanned in a row\'s place for an identical copy of that row', async () => {
    const twin = (name) => ({ ...demoOf(name, [1]), file_key: '900-aa', file_tail: 'bb' });
    const [other, original, repaired] = [demoOf('other', [8]), twin('stalled'), twin('stalled_repaired')];
    h.outcome = { demos: [repaired], unchanged: 0, copies: [], cancelled: false };
    const t = make([other, original]);
    const { added } = await t.scan.scanFor([repaired.path], { pickedFiles: true, besides: original });
    expect(h.known.map((d) => d.path)).toEqual([other.path]);
    expect(added).toEqual([repaired.path]);
    expect(t.demos).toEqual([other, original, repaired]);
    expect(t.offerIdenticalCopies).not.toHaveBeenCalled();
    // Any other scan still leaves the copy out.
    const plain = make([other, original]);
    await plain.scan.scanFor([repaired.path], { pickedFiles: true });
    expect(plain.demos).toEqual([other, original]);
  });

  it('adds a demo with a row\'s size, start and end that the scan read whole and found to differ', async () => {
    const alike = { file_key: '10-aa', file_tail: 'e1' };
    const [whole, stick] = [{ ...demoOf('whole', [1, 2]), ...alike }, { ...demoOf('stick', [1]), ...alike }];
    h.outcome = { demos: [stick], unchanged: 0, copies: [], differing: [{ path: stick.path, other: whole.path.toUpperCase(), path_holds: 's', other_holds: 'w' }], cancelled: false };
    const t = make([whole]);
    await t.scan.triggerAutoScan([stick.path], { pickedFiles: true });
    expect(t.demos).toEqual([whole, stick]);
    expect(t.offerIdenticalCopies).not.toHaveBeenCalled();
    expect(t.demos.map((d) => d.file_full)).toEqual(['w', 's']);

    // Scanned again alone, the row keeps it, unless its file is another one now.
    const [here, old] = [t.demos[1], { ...t.demos[1], file_tail: undefined }];
    for (const [row, now, kept] of [[here, {}, 's'], [here, { file_tail: 'e2' }, undefined], [old, {}, 's'], [old, { modified_unix_secs: 9 }, undefined]]) {
      t.demos[1] = { ...row };
      h.outcome = { demos: [{ ...demoOf('stick', [1]), ...alike, ...now }], unchanged: 0, copies: [], cancelled: false };
      await t.scan.triggerAutoScan([stick.path]);
      expect(t.demos[1].file_full).toBe(kept);
    }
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

  it('fills in how an unchanged demo from an older project ends, with no unsaved mark (#1972)', async () => {
    const full = demoOf('full', [1, 2]);
    h.outcome = {
      demos: [], unchanged: 1, copies: [], cancelled: false,
      file_tails: [{ path: full.path, file_key: full.file_key, file_tail: 'e1' }],
    };
    const t = make([full], vi.fn());
    await t.scan.triggerAutoScan([full.path]);
    expect(t.demos[0].file_tail).toBe('e1');
    expect(t.order).not.toContain('mark');
    expect(t.order).toContain('own');
    expect(h.logs).toContain('[scan] noted how 1 demo of an older project ends, to tell damaged copies from it');
  });

  it('keeps the work a damaged file\'s scan has no highlight for with its row, and puts it back with the whole file (#1972)', async () => {
    const whole = demoOf('full', [1, 2]);
    Object.assign(whole.streaks[1], { notes: 'n', curation: 'Keep' });
    const t = make([whole], vi.fn());
    const rescan = async (scanned) => {
      h.outcome = { demos: [scanned], unchanged: 0, copies: [], cancelled: false };
      await t.scan.triggerAutoScan([scanned.path]);
    };
    await rescan(demoOf('full', [], { damage: { bytes_unread: 70 << 20 } }));
    expect(t.demos[0].setAside).toEqual([whole.streaks[1]]);
    await rescan(demoOf('full', [1, 2]));
    expect(t.demos[0].setAside).toBeUndefined();
    expect(t.demos[0].streaks[1]).toMatchObject({ notes: 'n', curation: 'Keep' });
  });

  it('tells the scan of rows an older Studio scanned too, to be read again (#1972)', async () => {
    const [full, older] = [demoOf('full', [1, 2]), demoOf('older', [1])];
    // One with no key is told of too, so its file is never taken for a copy (#2059).
    const keyless = { ...demoOf('keyless', [1]), file_key: undefined };
    older.highlights_version = 1;
    h.outcome = { demos: [], unchanged: 1, copies: [], cancelled: false };
    await make([full, older, keyless], vi.fn()).scan.triggerAutoScan([full.path]);
    expect(h.known.map((k) => k.path)).toEqual([full.path, older.path, keyless.path]);
    expect(h.known.map((k) => k.outdated)).toEqual([false, true, true]);
    expect(h.known[2].file_key).toBe('');
  });

  // Settling the copies can move that work on and says so: that comes last.
  it('says what a rescan kept before the copies are settled (#1972)', async () => {
    const row = demoOf('a', [1]);
    row.streaks[0].notes = 'n';
    const old = demoOf('a_old', [1]);
    let said;
    const t = make([row], async () => {
      said = showToast.mock.calls.map(([text]) => text);
      return { leftOut: [], replaced: [] };
    });
    h.outcome = { demos: [demoOf('a', [8]), old], unchanged: 0, copies: [], cancelled: false };
    await t.scan.triggerAutoScan([row.path, old.path], { leaveOutCopies: true });
    expect(said.join('\n')).toContain('Rescan kept the work on 0 of 1 highlight');
  });

  it('forgets what a repair of each demo it read came to, added or read again, as the file may not be the one tried (#1974)', async () => {
    const [full, short] = [demoOf('full', [1, 2]), demoOf('short', [1])];
    h.outcome = { demos: [demoOf('full', [1, 2]), short], unchanged: 3, copies: [], cancelled: false };
    await make([full], async () => ({ leftOut: [], replaced: [] })).scan.triggerAutoScan([full.path, short.path]);
    expect(forgetRepairTry.mock.calls.map(([path]) => path)).toEqual([full.path, short.path]);
  });
});
