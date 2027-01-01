import { describe, it, expect, vi, beforeEach } from 'vitest';

// A Split's or Repair's new demos take the original's row only once their
// scan is over, and Cancel Scan keeps the original (#1735).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), repairDemo: vi.fn(),
  demoSplitStatus: vi.fn(), demoRepairable: vi.fn(), cancelDemoRepair: vi.fn(), demosWithoutDirectory: vi.fn(),
  filesExist: vi.fn(async (paths) => paths.map(() => true)),
}));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn(() => 'Repaired and split') }));
vi.mock('./repair_status.js', () => ({ noteRepairResult: vi.fn() }));
// The carry itself is split_carry.js's (its own tests): here, which row it
// reads and which pieces it is given.
vi.mock('./split_carry.js', async (orig) => ({
  ...(await orig()),
  matchSplitHighlights: vi.fn(() => ({ carried: [], joined: [], uncarried: [], setAside: [], holder: null })),
  keepQueuedPieceWork: vi.fn((result) => result),
  applyCarriedWork: vi.fn(() => new Map()),
  carryReport: vi.fn(() => ({ log: [], toast: null })),
}));
vi.mock('./repair_carry.js', () => ({ repairCarryReport: vi.fn(() => ({ log: [], toast: null })) }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70,
  nest: vi.fn(() => ({})),
  placed: vi.fn(() => ({})),
  queueProgress: vi.fn(() => ({ begin: vi.fn(() => 1), show: vi.fn(), end: vi.fn(), ms: vi.fn(() => 0) })),
}));

const { COPY_UNUSED, swapInScanned } = await import('./queue_swap.js');
const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { filesExist, logFrontendEvent, splitDemoAuto, repairDemo, demoSplitStatus } = await import('./ipc_bridge.js');
const { repairThenSplit } = await import('./repair_split.js');
const { keepQueuedPieceWork, matchSplitHighlights } = await import('./split_carry.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');
const { durationTextMs } = await import('./time_format.js');

const demo = (name) => ({ path: `C:/demos/${name}`, name, streaks: [] });

/**
 * A queue whose scan, like queue_scan.js's, puts `adds` (demos) in, tells
 * `onAdded` the paths it put in as new rows, then resolves `result` with
 * `added` (or, with `throws`, rejects after adding). `before(q)` runs at the
 * start of the scan's turn, for what another scan did meanwhile. It records
 * whether `original` was still queued when the scan ran.
 */
function queueWith(demos, { adds = [], result = { ok: true, cancelled: false }, original = null, before = null, throws = null } = {}) {
  const q = { demos: [...demos], heldDuringScan: null };
  q.getDemos = () => q.demos;
  q.removeDemo = vi.fn((d) => { q.demos = q.demos.filter((x) => x !== d); });
  q.scan = vi.fn(async (paths, opts = {}) => {
    before?.(q);
    q.heldDuringScan = original ? q.demos.includes(original) : null;
    const added = [];
    adds.forEach((d) => {
      const i = q.demos.findIndex((x) => x.path === d.path);
      if (i === -1) {
        q.demos.push(d);
        added.push(d.path);
      } else {
        q.demos[i] = d; // a rescan puts a new object in the same row
      }
    });
    if (added.length > 0) opts.onAdded?.(added);
    if (throws) throw throws;
    return { ...result, added };
  });
  return q;
}

beforeEach(() => vi.clearAllMocks());

describe('swapInScanned', () => {
  const original = demo('two_maps.dem');
  const piece1 = demo('two_maps_1_dod_anzio.dem');
  const piece2 = demo('two_maps_2_dod_flash.dem');
  const paths = [piece1.path, piece2.path];

  it('keeps the original row in the queue while the scan runs, and takes it out once its demos are in', async () => {
    const q = queueWith([original], { adds: [piece1, piece2], original });
    expect(await swapInScanned(q, original, paths, { pickedFiles: true })).toEqual({ from: original, queued: [], rows: [piece1, piece2] });
    expect(q.heldDuringScan).toBe(true);
    expect(q.scan).toHaveBeenCalledWith(paths, expect.objectContaining({ pickedFiles: true, besides: original }));
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it('has the row ask afresh whether it is split, so one kept seconds after the last check offers Add its maps', async () => {
    const { splitStatus } = await import('./split_status.js');
    demoSplitStatus.mockResolvedValueOnce({ split: false, files: [] }).mockResolvedValueOnce({ split: true, files: ['p.dem'] });
    await splitStatus.check(original.path, ['dod_anzio', 'dod_flash']);
    const q = queueWith([original], { result: { ok: true, cancelled: true } });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(await splitStatus.check(original.path, ['dod_anzio', 'dod_flash'])).toEqual({ split: true, files: ['p.dem'] });
  });

  it('keeps the original when Cancel stopped the scan before it added anything', async () => {
    const q = queueWith([original], { result: { ok: true, cancelled: true, addedNothingCancelled: true } });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(q.demos).toEqual([original]);
    expect(q.removeDemo).not.toHaveBeenCalled();
  });

  it('takes the demos a cancelled scan added back out, and keeps the original', async () => {
    const q = queueWith([original], { adds: [piece1], result: { ok: true, cancelled: true, addedNothingCancelled: false } });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(q.demos).toEqual([original]);
  });

  it('leaves in a new demo that was in the queue before the scan', async () => {
    const other = demo('other.dem');
    const queuedPiece = { ...piece1 };
    const q = queueWith([other, queuedPiece, original], { adds: [piece1, piece2], result: { ok: true, cancelled: true } });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(q.demos).toEqual([other, piece1, original]);
  });

  it('leaves in a piece another scan added while this one waited its turn, and its work', async () => {
    // An Add Folder ahead in the chain lists the new piece 1 and adds it;
    // the user marks a highlight on it; then Cancel stops this scan, which
    // added piece 2 only.
    const marked = { ...piece1, streaks: [{ notes: 'keep me' }] };
    const q = queueWith([original], {
      adds: [piece2], result: { ok: true, cancelled: true },
      before: (queue) => { queue.demos.push(marked); },
    });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(q.demos).toEqual([original, marked]);
  });

  it('keeps the original when the scan failed, and takes out what it added first', async () => {
    const q = queueWith([original], { adds: [piece1], result: { ok: false, cancelled: false } });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(q.demos).toEqual([original]);
  });

  it('names the files that are gone when their scan failed, and none when that cannot be told', async () => {
    const failed = () => queueWith([original], { result: { ok: false, cancelled: false } });
    const missedBy = async (q) => {
      const onMissing = vi.fn();
      await swapInScanned({ ...q, getDemos: q.getDemos, onMissing }, original, paths);
      return onMissing.mock.calls;
    };
    filesExist.mockResolvedValueOnce([true, false, true]);
    expect(await missedBy(failed())).toEqual([[['two_maps_1_dod_anzio.dem'], []]]);
    filesExist.mockResolvedValueOnce(null);
    expect(await missedBy(failed())).toEqual([]);
    // The original is away too, as on a drive that was unplugged.
    filesExist.mockResolvedValueOnce([false, false, false]);
    expect(await missedBy(failed())).toEqual([]);
  });

  it('keeps the original when the scan throws, and rejects', async () => {
    const q = queueWith([original]);
    q.scan.mockRejectedValueOnce(new Error('boom'));
    await expect(swapInScanned(q, original, paths)).rejects.toThrow('boom');
    expect(q.demos).toEqual([original]);
  });

  it('takes the pieces back out when the scan rejects after adding them, and rejects', async () => {
    const q = queueWith([original], { adds: [piece1], throws: new Error('copies question failed') });
    await expect(swapInScanned(q, original, paths)).rejects.toThrow('copies question failed');
    expect(q.demos).toEqual([original]);
  });

  it('takes out the row at the original\'s path when another scan rescanned it into a new object meanwhile', async () => {
    const rescanned = { ...original, streaks: [{ notes: 'rescanned' }] };
    const q = queueWith([original], {
      adds: [piece1, piece2],
      before: (queue) => { queue.demos[0] = rescanned; },
    });
    expect((await swapInScanned(q, original, paths)).from).toBe(rescanned);
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it('keeps the original when a piece is gone from disk and the scan added only the other, and takes that back out', async () => {
    const onMissing = vi.fn();
    const q = queueWith([original], { adds: [piece2] });
    filesExist.mockResolvedValueOnce([true, false]);
    expect(await swapInScanned({ ...q, getDemos: q.getDemos, onMissing }, original, paths)).toBeNull();
    expect(q.demos).toEqual([original]);
    expect(onMissing).toHaveBeenCalledWith(['two_maps_1_dod_anzio.dem'], [], []);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueSwapMissingLog('two_maps.dem', ['two_maps_1_dod_anzio.dem']));
  });

  it('tells a piece the scan could not read, still there, from one that is gone (#2616)', async () => {
    const onMissing = vi.fn();
    const q = queueWith([original]);
    filesExist.mockResolvedValueOnce([true, true, false]);
    expect(await swapInScanned({ ...q, getDemos: q.getDemos, onMissing }, original, paths)).toBeNull();
    expect(filesExist).toHaveBeenCalledWith([original.path, ...paths]);
    expect(onMissing.mock.calls).toEqual([[['two_maps_2_dod_flash.dem'], [], ['two_maps_1_dod_anzio.dem']]]);
    expect(logFrontendEvent.mock.calls).toEqual([
      [STRINGS.MAIN.queueSwapMissingLog('two_maps.dem', ['two_maps_2_dod_flash.dem'])],
      [STRINGS.MAIN.queueSwapUnreadLog('two_maps.dem', ['two_maps_1_dod_anzio.dem'])],
    ]);
  });

  it('takes the demos it added back out before it looks which files are gone', async () => {
    const q = queueWith([original], { adds: [piece2] });
    filesExist.mockImplementationOnce(async () => {
      expect(q.demos).toEqual([original]);
      return [true, true];
    });
    expect(await swapInScanned(q, original, paths)).toBeNull();
    expect(filesExist).toHaveBeenCalledTimes(1);
  });

  it('counts the queued row a left-out piece is an identical copy of as that piece, and says so (#2444)', async () => {
    const twin = demo('anzio_from_usb.dem');
    const onSwapped = vi.fn(() => expect(q.demos).toEqual([twin, piece2]));
    const q = queueWith([original, twin], {
      adds: [piece2], result: { ok: true, cancelled: false, copies: [{ demo: { path: piece1.path, name: piece1.name }, sameAs: twin, queued: true }] },
    });
    const done = { from: original, queued: [twin.path], rows: [twin, piece2] };
    expect(await swapInScanned({ ...q, getDemos: q.getDemos, onSwapped }, original, paths)).toEqual(done);
    expect(onSwapped.mock.calls).toEqual([[done]]);
    expect(logFrontendEvent.mock.calls).toEqual([[
      '[queue] two_maps.dem: anzio_from_usb.dem, in the queue already, is identical to two_maps_1_dod_anzio.dem and stands for it']]);
  });

  it('keeps the original when the row a left-out piece copies left the queue while the scan ran, rather than calling the piece gone', async () => {
    const onMissing = vi.fn();
    const q = queueWith([original], {
      adds: [piece2],
      result: { ok: true, cancelled: false, copies: [], copiesGone: [{ demo: { path: piece1.path, name: piece1.name }, sameAs: { path: 'D:/usb/anzio_from_usb.dem', name: 'anzio_from_usb.dem' } }] },
    });
    expect(await swapInScanned({ ...q, getDemos: q.getDemos, onMissing }, original, paths)).toBeNull();
    expect(q.demos).toEqual([original]);
    const copies = [{ file: 'two_maps_1_dod_anzio.dem', row: 'anzio_from_usb.dem', why: COPY_UNUSED.LEFT }];
    expect(onMissing).toHaveBeenCalledWith([], copies, []);
    expect(logFrontendEvent).toHaveBeenCalledTimes(1);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueSwapCopyLog('two_maps.dem', copies));
    expect(STRINGS.MAIN.queueKeptMissing('two_maps.dem', 'Add its maps', [], copies)).toBe(
      'two_maps.dem stays in the queue: two_maps_1_dod_anzio.dem is an identical copy of anzio_from_usb.dem, which is no longer in the queue, so nothing was put in its place. To finish, press Add its maps on its row.');
  });

  it('counts a piece queued before the scan as in, and reports it as queued already', async () => {
    const q = queueWith([piece1, original], { adds: [piece2] });
    expect(await swapInScanned(q, original, paths)).toEqual({ from: original, queued: [piece1.path], rows: [piece1, piece2] });
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it("carries nothing when the original's row left the queue before the scan ended", async () => {
    const q = queueWith([original], { adds: [piece1, piece2], before: (queue) => { queue.demos = queue.demos.filter((d) => d !== original); } });
    expect(await swapInScanned(q, original, paths)).toEqual({ from: null, queued: [], rows: [piece1, piece2] });
    expect(q.demos).toEqual([piece1, piece2]);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueSwapRowGoneLog('two_maps.dem'));
  });
});

describe("swapInScanned's beforeSwap, a question asked before the original's row leaves (#1735)", () => {
  const original = demo('two_maps.dem');
  const piece1 = demo('two_maps_1_dod_anzio.dem');
  const piece2 = demo('two_maps_2_dod_flash.dem');
  const paths = [piece1.path, piece2.path];

  it('asks with every demo in and the original still queued, naming those queued before, and swaps on yes', async () => {
    const q = queueWith([original, piece1], { adds: [piece2] });
    const looks = [];
    const beforeSwap = vi.fn((look) => {
      expect(q.demos).toEqual([original, piece1, piece2]);
      looks.push(look());
      return looks.length > 1 || Promise.resolve(true);
    });
    expect(await swapInScanned(q, original, paths, { beforeSwap })).toEqual({ from: original, queued: [piece1.path], rows: [piece1, piece2] });
    // Again after the question, which can have been open for long.
    const swap = { original, queued: [piece1.path], rows: [piece1, piece2] };
    expect(looks).toEqual([swap, swap]);
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it('keeps the original on no, taking out only what its scan added and giving its group place back', async () => {
    const q = queueWith([original, piece1], { adds: [piece2] });
    const { scan } = q;
    q.scan = async (p, opts) => { const r = await scan(p, opts); opts.beforeGrouping([piece2], { cancelled: false }); return r; };
    const giveBack = vi.fn();
    expect(await swapInScanned(q, original, paths, { beforeSwap: async () => false, beforeGrouping: () => giveBack })).toBeNull();
    expect(q.demos).toEqual([original, piece1]);
    expect(giveBack).toHaveBeenCalledTimes(1);
  });

  it('asks nothing after a Cancel Scan, nor while a piece is missing', async () => {
    const beforeSwap = vi.fn();
    await swapInScanned(queueWith([original], { adds: [piece1, piece2], result: { ok: true, cancelled: true } }), original, paths, { beforeSwap });
    await swapInScanned(queueWith([original], { adds: [piece2] }), original, paths, { beforeSwap });
    expect(beforeSwap).not.toHaveBeenCalled();
  });
});

describe('Split Maps from the queue', () => {
  const original = demo('two_maps.dem');
  const piece1 = demo('two_maps_split1_anzio.dem');
  const piece2 = demo('two_maps_split2_flash.dem');
  const written = [{ path: piece1.path, index: 0 }, { path: piece2.path, index: 1 }];

  function split(q) {
    return createQueueSplit({
      getDemos: q.getDemos, removeDemo: q.removeDemo, scan: q.scan,
      getTakeIndex: () => ({}), refreshQueue: vi.fn(), pickedDemosPresent: vi.fn(),
    });
  }

  it('keeps the demo in the queue until its maps are in', async () => {
    splitDemoAuto.mockResolvedValueOnce({ written, left_out: [], cancelled: false });
    const q = queueWith([original], { adds: [piece1, piece2], original });
    expect(await split(q).splitQueuedDemo(original)).toBe(true);
    expect(q.heldDuringScan).toBe(true);
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it('keeps the demo when Cancel Scan stops the scan of its maps, and says so, with how long it took', async () => {
    splitDemoAuto.mockResolvedValueOnce({ written, left_out: [], cancelled: false });
    const q = queueWith([original], { adds: [piece1], result: { ok: true, cancelled: true } });
    expect(await split(q).splitQueuedDemo(original)).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKept('two_maps.dem'), 'warning', 10000);
    expect(STRINGS.MAIN.queueSplitKept('two_maps.dem')).toContain('Add its maps');
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKeptLog('two_maps.dem', durationTextMs(0)));
    expect(STRINGS.MAIN.queueSplitKeptLog('two_maps.dem', '2.0 s')).toContain('after 2.0 s');
  });

  it('says the demo stays when the scan of its maps rejects, and takes the pieces back out', async () => {
    splitDemoAuto.mockResolvedValueOnce({ written, left_out: [], cancelled: false });
    const q = queueWith([original], { adds: [piece1], throws: new Error('boom') });
    await expect(split(q).splitQueuedDemo(original)).rejects.toThrow('boom');
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKept('two_maps.dem'), 'warning', 10000);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKeptLog('two_maps.dem', durationTextMs(0)));
  });

  it('carries the work from the row at its path when a rescan replaced it while the scan waited', async () => {
    splitDemoAuto.mockResolvedValueOnce({ written, left_out: [], cancelled: false });
    const rescanned = { ...original, streaks: [{ notes: 'latest' }] };
    const q = queueWith([original], { adds: [piece1, piece2], before: (queue) => { queue.demos[0] = rescanned; } });
    expect(await split(q).splitQueuedDemo(original)).toBe(true);
    expect(q.demos).toEqual([piece1, piece2]);
    expect(matchSplitHighlights).toHaveBeenCalledWith(rescanned, expect.any(Array));
  });

  it('Add its maps after a kept split puts the pieces already on disk in, carries the work, and writes nothing again', async () => {
    splitDemoAuto.mockResolvedValueOnce({ written, left_out: [], cancelled: false });
    const kept = queueWith([original], { adds: [piece1], result: { ok: true, cancelled: true } });
    const queueSplit = split(kept);
    expect(await queueSplit.splitQueuedDemo(original)).toBe(false);
    expect(kept.demos).toEqual([original]);

    // The same queue; its next scan finishes.
    kept.scan.mockImplementationOnce(async (paths, opts = {}) => {
      kept.demos.push(piece1, piece2);
      opts.onAdded?.([piece1.path, piece2.path]);
      return { ok: true, cancelled: false, added: [piece1.path, piece2.path] };
    });
    matchSplitHighlights.mockClear();
    expect(await queueSplit.addSplitPieces(original, ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'])).toBe(true);
    expect(splitDemoAuto).toHaveBeenCalledTimes(1);
    expect(kept.scan).toHaveBeenLastCalledWith([piece1.path, piece2.path], expect.objectContaining({ pickedFiles: true }));
    expect(kept.demos).toEqual([piece1, piece2]);
    const [from, pieces] = matchSplitHighlights.mock.calls[0];
    expect(from).toBe(original);
    expect(pieces.map((p) => [p.path, p.splitIndex])).toEqual([[piece1.path, 0], [piece2.path, 1]]);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueAddPiecesStartLog('two_maps.dem', 2));
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueAddPiecesEndLog('two_maps.dem', durationTextMs(0)));
  });

  it("Add its maps onto pieces already queued tells the carry which rows were queued before, so their own work stays", async () => {
    // Add Folder queued piece 1 (with a note of its own) before Add its maps.
    const queuedPiece = { ...piece1, streaks: [{ notes: 'piece own note' }] };
    const q = queueWith([original, queuedPiece], { adds: [piece2] });
    expect(await split(q).addSplitPieces(original, ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'])).toBe(true);
    expect(q.demos).toEqual([queuedPiece, piece2]);
    expect(keepQueuedPieceWork).toHaveBeenCalledWith(expect.anything(), [piece1.path]);
  });

  it('Add its maps keeps the demo, with a toast that names the gone piece, when one was deleted since', async () => {
    const q = queueWith([original], { adds: [piece2] });
    filesExist.mockResolvedValueOnce([true, false]);
    expect(await split(q).addSplitPieces(original, ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'])).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(matchSplitHighlights).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueKeptMissing('two_maps.dem', 'Add its maps', ['two_maps_split1_anzio.dem']), 'warning', 10000);
  });

  it('Add its maps says a piece that is there but was not read could not be added, and names no button: the row may offer Split again (#2616)', async () => {
    const q = queueWith([original], { adds: [piece2] });
    expect(await split(q).addSplitPieces(original, ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'])).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(showToast.mock.lastCall[0]).toBe(
      "two_maps.dem stays in the queue: two_maps_split1_anzio.dem couldn't be added to the queue, so nothing was put in its place.");
  });

  it('Add its maps names the maps, not the button they would be added with, when all were deleted since', async () => {
    const q = queueWith([original], { result: { ok: false, cancelled: false } });
    const pieces = ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'];
    filesExist.mockResolvedValueOnce([true, false, false]);
    expect(await split(q).addSplitPieces(original, pieces)).toBe(false);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueKeptMissing('two_maps.dem', 'Add its maps', pieces), 'warning', 10000);
  });

  it('Add its maps does nothing while a repair of the same demo runs', async () => {
    const { runRepairJob } = await import('./queue_repair_hint.js');
    let finish;
    const repairing = runRepairJob(original, () => new Promise((resolve) => { finish = resolve; }));
    const q = queueWith([original], { adds: [piece1, piece2] });
    expect(await split(q).addSplitPieces(original, ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'])).toBe(false);
    expect(q.scan).not.toHaveBeenCalled();
    expect(q.demos).toEqual([original]);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueAddPiecesBusyLog('two_maps.dem'));
    finish(false);
    await repairing;
  });

  it('carries nothing from a split whose row left the queue while its scan waited', async () => {
    splitDemoAuto.mockResolvedValueOnce({ written, left_out: [], cancelled: false });
    const q = queueWith([original], { adds: [piece1, piece2], before: (queue) => { queue.demos = []; } });
    expect(await split(q).splitQueuedDemo(original)).toBe(true);
    expect(matchSplitHighlights).not.toHaveBeenCalled();
  });

  it('Add its maps keeps the demo again when its scan is cancelled', async () => {
    const q = queueWith([original], { adds: [piece1], result: { ok: true, cancelled: true } });
    expect(await split(q).addSplitPieces(original, ['two_maps_split1_anzio.dem', 'two_maps_split2_flash.dem'])).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKept('two_maps.dem'), 'warning', 10000);
    expect(splitDemoAuto).not.toHaveBeenCalled();
  });
});

describe('Repair and Repair & Split from the queue', () => {
  const original = demo('damaged.dem');
  const repaired = demo('damaged_repaired.dem');

  function repair(q, copies = { remember: vi.fn() }) {
    return createQueueRepair({
      getDemos: q.getDemos, removeDemo: q.removeDemo, scan: q.scan,
      getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(), copies,
    });
  }

  it('a kept Repair & Split whose copy is _repaired-2.dem has Add its repair offer that copy, not the older _repaired.dem', async () => {
    const second = 'C:/demos/damaged_repaired-2.dem';
    const written = [
      { path: 'C:/demos/damaged_repaired-2_split1_anzio.dem', index: 0 },
      { path: 'C:/demos/damaged_repaired-2_split2_flash.dem', index: 1 },
    ];
    repairThenSplit.mockResolvedValueOnce({ result: { verdict: 'repaired', written: second, holes: [1] }, written });
    const { createRepairedCopyCheck } = await import('./repaired_copy.js');
    const copies = createRepairedCopyCheck({ exist: vi.fn() });
    const q = queueWith([original], { result: { ok: true, cancelled: true } });
    expect(await repair(q, copies).repairAndSplitQueuedDemo(original)).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(copies.last(original.path)).toBe(second);
  });

  it('Add its repair names the repaired demo and forgets it when it was deleted since', async () => {
    const q = queueWith([original], { result: { ok: false, cancelled: false } });
    const copies = { remember: vi.fn() };
    filesExist.mockResolvedValueOnce([true, false]);
    await repair(q, copies).addQueuedRepair(original, 'C:/demos/two_maps_repaired.dem');
    expect(showToast.mock.lastCall[0]).toContain('two_maps_repaired.dem');
    expect(showToast.mock.lastCall[0]).toContain('no longer');
    expect(copies.remember).not.toHaveBeenCalled();
  });

  it('a Repair & Split kept because a piece was deleted remembers nothing', async () => {
    const piece = demo('damaged_repaired_split1_anzio.dem');
    repairThenSplit.mockResolvedValueOnce({ result: { verdict: 'repaired', written: repaired.path, holes: [1] }, written: [{ path: piece.path, index: 0 }] });
    const copies = { remember: vi.fn() };
    const q = queueWith([original]);
    filesExist.mockResolvedValueOnce([true, false]);
    expect(await repair(q, copies).repairAndSplitQueuedDemo(original)).toBe(false);
    expect(copies.remember).not.toHaveBeenCalled();
  });

  it('a kept repair whose copy is _repaired-2.dem has Add its repair offer that file', async () => {
    const second = 'C:/demos/damaged_repaired-2.dem';
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: second, holes: [], percent_kept: 99.5 });
    const { createRepairedCopyCheck } = await import('./repaired_copy.js');
    const copies = createRepairedCopyCheck({ exist: vi.fn() });
    const q = queueWith([original], { result: { ok: true, cancelled: true } });
    expect(await repair(q, copies).repairQueuedDemo(original)).toBe(true);
    expect(copies.last(original.path)).toBe(second);
  });

  it('a kept repair of a demo that only stalled names the button its row then offers (#2297)', async () => {
    const stalled = { ...original, stall_stop_secs: 335.5, damage: null };
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: repaired.path, holes: [], percent_kept: 100 });
    const { createRepairedCopyCheck } = await import('./repaired_copy.js');
    const { stalledRepairHint } = await import('./queue_repair_hint.js');
    const copies = createRepairedCopyCheck({ exist: vi.fn() });
    const q = queueWith([stalled], { result: { ok: true, cancelled: true } });
    const { addQueuedRepair, repairQueuedDemo } = repair(q, copies);
    expect(await repairQueuedDemo(stalled)).toBe(true);
    const [kept] = showToast.mock.calls.at(-1);
    vi.stubGlobal('document', { createElement: () => ({ dataset: {}, append(...nodes) { this.buttons = nodes; }, addEventListener: vi.fn() }) });
    try {
      const hint = stalledRepairHint(stalled, { addRepair: addQueuedRepair }, { copy: copies });
      expect(hint.hidden).toBe(false);
      expect(kept).toContain(`Press ${hint.buttons[0].textContent} on its row`);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('Add its repair onto a copy already queued tells the carry it was queued before', async () => {
    const queuedCopy = { ...repaired, streaks: [{ notes: 'own' }] };
    const q = queueWith([original, queuedCopy]);
    expect(await repair(q).addQueuedRepair(original, repaired.path)).toBe(queuedCopy);
    expect(keepQueuedPieceWork).toHaveBeenCalledWith(expect.anything(), [repaired.path]);
  });

  it('Add its repair keeps the demo, naming the copy, when the copy was deleted since', async () => {
    const copies = { remember: vi.fn() };
    const q = queueWith([original]);
    filesExist.mockResolvedValueOnce([true, false]);
    expect(await repair(q, copies).addQueuedRepair(original, repaired.path)).toBe(true);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueKeptMissing('damaged.dem', 'Add its repair', ['damaged_repaired.dem']), 'warning', 10000);
    expect(copies.remember).not.toHaveBeenCalled();
  });

  it('a repair kept because the row its copy is identical to left the queue is remembered, since its file is there', async () => {
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: repaired.path, holes: [], percent_kept: 99.5 });
    const copies = { remember: vi.fn() };
    const q = queueWith([original], {
      result: { ok: true, cancelled: false, copies: [{ demo: { path: repaired.path }, sameAs: demo('twin.dem'), queued: true }] },
    });
    expect(await repair(q, copies).repairQueuedDemo(original)).toBe(true);
    expect(copies.remember).toHaveBeenCalledWith(original.path, repaired.path);
  });

  it('keeps the demo in the queue until its repaired demo is in', async () => {
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: repaired.path, holes: [], percent_kept: 99.5 });
    const q = queueWith([original], { adds: [repaired], original });
    expect(await repair(q).repairQueuedDemo(original)).toBe(repaired);
    expect(q.heldDuringScan).toBe(true);
    expect(q.demos).toEqual([repaired]);
  });

  it('keeps the demo when Cancel Scan stops the scan of its repaired demo, and says so', async () => {
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: repaired.path, holes: [], percent_kept: 99.5 });
    const q = queueWith([original], { result: { ok: true, cancelled: true } });
    // true: repaired, but the repaired demo is not in the queue (cut_off_demos.js).
    expect(await repair(q).repairQueuedDemo(original)).toBe(true);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.REPAIR.queueKept('damaged.dem'), 'warning', 10000);
    expect(STRINGS.REPAIR.queueKept('damaged.dem')).toContain('Add its repair');
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toContain(STRINGS.REPAIR.queueKeptLog('damaged.dem', durationTextMs(0)));
  });

  it('resolves true, not the older row, when a cancelled repair\'s copy was queued before', async () => {
    // A folder scan queues <name>_repaired.dem next to its original.
    const queuedCopy = { ...repaired };
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: repaired.path, holes: [], percent_kept: 99.5 });
    const q = queueWith([original, queuedCopy], { result: { ok: true, cancelled: true } });
    expect(await repair(q).repairQueuedDemo(original)).toBe(true);
    expect(q.demos).toEqual([original, queuedCopy]);
  });

  it('Add its repair puts the repair already on disk in, carries the work from the row, and repairs nothing again', async () => {
    const q = queueWith([original], { adds: [repaired], original });
    expect(await repair(q).addQueuedRepair(original, repaired.path)).toBe(repaired);
    expect(repairDemo).not.toHaveBeenCalled();
    expect(q.scan).toHaveBeenCalledWith([repaired.path], expect.objectContaining({ pickedFiles: true }));
    expect(q.demos).toEqual([repaired]);
    const [from, pieces] = matchSplitHighlights.mock.calls[0];
    expect(from).toBe(original);
    expect(pieces.map((p) => [p.path, p.splitIndex])).toEqual([[repaired.path, 0]]);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.REPAIR.queueAddRepairStartLog('damaged.dem'));
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.REPAIR.queueEndLog('damaged.dem', durationTextMs(0)));
  });

  it('Add its repair keeps the demo again when its scan is cancelled, and resolves true', async () => {
    const q = queueWith([original], { adds: [repaired], result: { ok: true, cancelled: true } });
    expect(await repair(q).addQueuedRepair(original, repaired.path)).toBe(true);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.REPAIR.queueKept('damaged.dem'), 'warning', 10000);
  });

  it('keeps the demo when Cancel Scan stops the scan of its Repair & Split pieces, pointing to Add its maps', async () => {
    const piece = demo('damaged_repaired_split1_anzio.dem');
    repairThenSplit.mockResolvedValueOnce({ result: { holes: [1] }, written: [{ path: piece.path, index: 0 }] });
    const q = queueWith([original], { adds: [piece], result: { ok: true, cancelled: true } });
    expect(await repair(q).repairAndSplitQueuedDemo(original)).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.REPAIR.queueRepairSplitKept('damaged.dem'), 'warning', 10000);
    expect(STRINGS.REPAIR.queueRepairSplitKept('damaged.dem')).toContain('Add its maps');
  });
});
