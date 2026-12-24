import { describe, it, expect, vi, beforeEach } from 'vitest';

// A Split's or Repair's new demos take the original's row only once their
// scan is over, and Cancel Scan keeps the original (#1735).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), repairDemo: vi.fn(),
  demoSplitStatus: vi.fn(), demoRepairable: vi.fn(), cancelDemoRepair: vi.fn(), demosWithoutDirectory: vi.fn(),
}));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairResult: vi.fn() }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70,
  nest: vi.fn(() => ({})),
  placed: vi.fn(() => ({})),
  queueProgress: vi.fn(() => ({ begin: vi.fn(() => 1), show: vi.fn(), end: vi.fn(), ms: vi.fn(() => 0) })),
}));

const { swapInScanned } = await import('./queue_swap.js');
const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { logFrontendEvent, splitDemoAuto, repairDemo } = await import('./ipc_bridge.js');
const { repairThenSplit } = await import('./repair_split.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');
const { durationTextMs } = await import('./time_format.js');

const demo = (name) => ({ path: `C:/demos/${name}`, name, streaks: [] });

/** A queue whose scan puts `adds` (demos) in, then resolves `result`; it
 *  records whether `original` was still queued when the scan ran. */
function queueWith(demos, { adds = [], result = { ok: true, cancelled: false }, original = null } = {}) {
  const q = { demos: [...demos], heldDuringScan: null };
  q.getDemos = () => q.demos;
  q.removeDemo = vi.fn((d) => { q.demos = q.demos.filter((x) => x !== d); });
  q.scan = vi.fn(async () => {
    q.heldDuringScan = original ? q.demos.includes(original) : null;
    adds.forEach((d) => {
      const i = q.demos.findIndex((x) => x.path === d.path);
      if (i === -1) q.demos.push(d);
      else q.demos[i] = d; // a rescan puts a new object in the same row
    });
    return result;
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
    expect(await swapInScanned(q, original, paths, { pickedFiles: true })).toBe(true);
    expect(q.heldDuringScan).toBe(true);
    expect(q.scan).toHaveBeenCalledWith(paths, { pickedFiles: true });
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it('keeps the original when Cancel stopped the scan before it added anything', async () => {
    const q = queueWith([original], { result: { ok: true, cancelled: true, addedNothingCancelled: true } });
    expect(await swapInScanned(q, original, paths)).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(q.removeDemo).not.toHaveBeenCalled();
  });

  it('takes the demos a cancelled scan added back out, and keeps the original', async () => {
    const q = queueWith([original], { adds: [piece1], result: { ok: true, cancelled: true, addedNothingCancelled: false } });
    expect(await swapInScanned(q, original, paths)).toBe(false);
    expect(q.demos).toEqual([original]);
  });

  it('leaves in a new demo that was in the queue before the scan', async () => {
    const other = demo('other.dem');
    const queuedPiece = { ...piece1 };
    const q = queueWith([other, queuedPiece, original], { adds: [piece1, piece2], result: { ok: true, cancelled: true } });
    expect(await swapInScanned(q, original, paths)).toBe(false);
    expect(q.demos).toEqual([other, piece1, original]);
  });

  it('keeps the original when the scan failed', async () => {
    const q = queueWith([original], { result: { ok: false, cancelled: false } });
    expect(await swapInScanned(q, original, paths)).toBe(false);
    expect(q.demos).toEqual([original]);
  });

  it('keeps the original when the scan throws, and rejects', async () => {
    const q = queueWith([original]);
    q.scan.mockRejectedValueOnce(new Error('boom'));
    await expect(swapInScanned(q, original, paths)).rejects.toThrow('boom');
    expect(q.demos).toEqual([original]);
  });
});

describe('Split Maps from the queue', () => {
  const original = demo('two_maps.dem');
  const piece1 = demo('two_maps_1_dod_anzio.dem');
  const piece2 = demo('two_maps_2_dod_flash.dem');
  const written = [{ path: piece1.path, index: 0 }, { path: piece2.path, index: 1 }];

  function split(q) {
    return createQueueSplit({
      getDemos: q.getDemos, removeDemo: q.removeDemo, scan: q.scan,
      getTakeIndex: () => ({}), refreshQueue: vi.fn(), pickedDemosPresent: vi.fn(),
    });
  }

  it('keeps the demo in the queue until its maps are in', async () => {
    splitDemoAuto.mockResolvedValueOnce(written);
    const q = queueWith([original], { adds: [piece1, piece2], original });
    expect(await split(q).splitQueuedDemo(original)).toBe(true);
    expect(q.heldDuringScan).toBe(true);
    expect(q.demos).toEqual([piece1, piece2]);
  });

  it('keeps the demo when Cancel Scan stops the scan of its maps, and says so', async () => {
    splitDemoAuto.mockResolvedValueOnce(written);
    const q = queueWith([original], { adds: [piece1], result: { ok: true, cancelled: true } });
    expect(await split(q).splitQueuedDemo(original)).toBe(false);
    expect(q.demos).toEqual([original]);
    expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKept('two_maps.dem'), 'warning', 10000);
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitKeptLog('two_maps.dem'));
  });
});

describe('Repair and Repair & Split from the queue', () => {
  const original = demo('damaged.dem');
  const repaired = demo('damaged_repaired.dem');

  function repair(q) {
    return createQueueRepair({
      getDemos: q.getDemos, removeDemo: q.removeDemo, scan: q.scan,
      getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(),
    });
  }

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
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toContain(STRINGS.REPAIR.queueKeptLog('damaged.dem', durationTextMs(0)));
  });

  it('keeps the demo when Cancel Scan stops the scan of its Repair & Split pieces', async () => {
    const piece = demo('damaged_repaired_1_dod_anzio.dem');
    repairThenSplit.mockResolvedValueOnce({ result: { holes: [1] }, written: [{ path: piece.path, index: 0 }] });
    const q = queueWith([original], { adds: [piece], result: { ok: true, cancelled: true } });
    expect(await repair(q).repairAndSplitQueuedDemo(original)).toBe(false);
    expect(q.demos).toEqual([original]);
  });
});
