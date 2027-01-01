import { describe, it, expect, vi, beforeEach } from 'vitest';

// Repairing a grouped demo part keeps the part in its group (#2081): the
// repaired demo takes the original's place inside the scan that adds it,
// before that scan's match grouping would ask to group the parts again.
const h = vi.hoisted(() => ({ result: null }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), repairDemo: async () => h.result, filesExist: vi.fn(async (paths) => paths.map(() => true)) }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn(() => 'Repaired and split') }));
vi.mock('./repair_status.js', () => ({ noteRepairResult: vi.fn() }));
vi.mock('./repair_carry.js', () => ({ repairCarryReport: () => ({ log: [], toast: null }) }));
vi.mock('./split_carry.js', async (orig) => ({
  ...(await orig()),
  matchSplitHighlights: () => ({ carried: [], joined: [], setAside: [], holder: null }), carryReport: () => ({ log: [], toast: null }),
  keepQueuedPieceWork: (result) => result,
}));
vi.mock('./set_aside_work.js', () => ({ applyMatchedWork: () => new Map(), differingQueuedWork: () => [] }));
vi.mock('./take_index.js', () => ({ renameUidsInTakeIndex: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn(), ms: () => 0 }),
}));

import { createQueueRepair } from './queue_repair.js';
import { filesExist } from './ipc_bridge.js';
import { repairThenSplit } from './repair_split.js';
import { showToast } from './toast.js';

const demo = (name) => ({ path: `C:\\demos\\${name}.dem`, name: `${name}.dem`, file_key: `key-${name}`, streaks: [] });

// `scanEnd` is how the scan ends: `cancelled` (Cancel Scan), `drop`, a
// path taken out of the queue during its grouping, or `skip`, a path the
// scan leaves out (a file deleted since it was written). A demo queued
// already is not scanned again, and a scan with nothing new groups nothing.
function make(queued, order, scanEnd = {}) {
  const t = { demos: queued, replaceInGroup: vi.fn((gone, copy) => order.push(['replace', gone.name, copy.name])) };
  t.repair = createQueueRepair({
    getDemos: () => t.demos,
    removeDemo: (d) => { t.demos = t.demos.filter((x) => x !== d); },
    // The scan queues the new demos, runs the hook, then its grouping, and
    // resolves as queue_scan.js's scanFor does.
    scan: async (paths, { beforeGrouping, onAdded }) => {
      const scanned = paths.filter((path) => path !== scanEnd.skip && !t.demos.some((d) => d.path === path));
      const added = scanned.map((path) => demo(path.replace(/^.*\\|\.dem$/g, '')));
      t.demos.push(...added);
      onAdded?.(scanned);
      const cancelled = Boolean(scanEnd.cancelled);
      if (added.length > 0) {
        beforeGrouping?.(added, { cancelled });
        order.push('grouping');
      }
      if (scanEnd.drop) t.demos = t.demos.filter((d) => d.path !== scanEnd.drop);
      return { ok: true, cancelled, addedNothingCancelled: false, copies: [], added: scanned };
    },
    getTakeIndex: () => ({}),
    refreshQueue: vi.fn(),
    renderQueue: vi.fn(),
    replaceInGroup: t.replaceInGroup,
  });
  return t;
}

describe('repairing a queued demo', () => {
  beforeEach(() => vi.clearAllMocks());

  it('puts the repaired demo in the original\'s place in its group before the scan groups the queue', async () => {
    const [p1, p2, p3] = [demo('p1'), demo('p2'), demo('p3')];
    h.result = { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [], percent_kept: 98.5, seconds_lost: 12 };
    const order = [];
    const t = make([p1, p2, p3], order);
    expect(await t.repair.repairQueuedDemo(p2)).toBeTruthy();
    expect(order).toEqual([['replace', 'p2.dem', 'p2_repaired.dem'], 'grouping']);
    expect(t.demos.map((d) => d.name)).toEqual(['p1.dem', 'p3.dem', 'p2_repaired.dem']);
  });

  it('touches no group when the repair saved nothing', async () => {
    const p2 = demo('p2');
    h.result = { verdict: 'not_damaged' };
    const order = [];
    const t = make([p2], order);
    expect(await t.repair.repairQueuedDemo(p2)).toBe(false);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
  });

  it('Repair & Split of a grouped part puts its first map\'s piece in its place before the scan groups the queue', async () => {
    const [p1, p2, p3] = [demo('p1'), demo('p2'), demo('p3')];
    repairThenSplit.mockResolvedValue({
      result: { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [{}] },
      written: [
        { path: 'C:\\demos\\p2_repaired_dod_anzio.dem', index: 0 },
        { path: 'C:\\demos\\p2_repaired_dod_flash.dem', index: 1 },
      ],
    });
    const order = [];
    const t = make([p1, p2, p3], order);
    expect(await t.repair.repairAndSplitQueuedDemo(p2)).toBe(true);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_repaired_dod_anzio.dem'], 'grouping']);
  });

  it('Repair & Split puts a first map\'s piece that was in the queue already in its place (#2263)', async () => {
    const [p1, p2, piece] = [demo('p1'), demo('p2'), demo('p2_repaired_dod_anzio')];
    repairThenSplit.mockResolvedValue({
      result: { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [{}] },
      written: [
        { path: 'C:\\demos\\p2_repaired_dod_anzio.dem', index: 0 },
        { path: 'C:\\demos\\p2_repaired_dod_flash.dem', index: 1 },
      ],
    });
    const order = [];
    const t = make([p1, p2, piece], order);
    expect(await t.repair.repairAndSplitQueuedDemo(p2)).toBe(true);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_repaired_dod_anzio.dem'], 'grouping']);
  });

  it('Repair & Split touches no group when no piece was written for the first map', async () => {
    const p2 = demo('p2');
    repairThenSplit.mockResolvedValue({
      result: { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [{}] },
      written: [{ path: 'C:\\demos\\p2_repaired_dod_flash.dem', index: 1 }],
    });
    const order = [];
    const t = make([p2], order);
    expect(await t.repair.repairAndSplitQueuedDemo(p2)).toBe(true);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
  });

  // #2256 with #1735: a Cancel Scan keeps the original's row, and with it
  // its place in its group; the repaired demo the scan put in comes out.
  it('leaves the group alone when Cancel Scan keeps the original', async () => {
    const [p1, p2, p3] = [demo('p1'), demo('p2'), demo('p3')];
    h.result = { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [], percent_kept: 98.5, seconds_lost: 12 };
    const order = [];
    const t = make([p1, p2, p3], order, { cancelled: true });
    expect(await t.repair.repairQueuedDemo(p2)).toBe(true);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
    expect(t.demos.map((d) => d.name)).toEqual(['p1.dem', 'p2.dem', 'p3.dem']);
  });

  it('Repair & Split leaves the group alone when Cancel Scan keeps the original', async () => {
    const [p1, p2] = [demo('p1'), demo('p2')];
    repairThenSplit.mockResolvedValue({
      result: { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [{}] },
      written: [
        { path: 'C:\\demos\\p2_repaired_dod_anzio.dem', index: 0 },
        { path: 'C:\\demos\\p2_repaired_dod_flash.dem', index: 1 },
      ],
    });
    const order = [];
    const t = make([p1, p2], order, { cancelled: true });
    expect(await t.repair.repairAndSplitQueuedDemo(p2)).toBe(false);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
    expect(t.demos.map((d) => d.name)).toEqual(['p1.dem', 'p2.dem']);
  });

  // queue_swap.js runs the group step only once every path is in: a piece
  // deleted before its scan keeps the original, so its place stays with it.
  it('Repair & Split leaves the group alone while one of its pieces is missing from the scan', async () => {
    const [p1, p2] = [demo('p1'), demo('p2')];
    repairThenSplit.mockResolvedValue({
      result: { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [{}] },
      written: [
        { path: 'C:\\demos\\p2_repaired_dod_anzio.dem', index: 0 },
        { path: 'C:\\demos\\p2_repaired_dod_flash.dem', index: 1 },
      ],
    });
    const order = [];
    const t = make([p1, p2], order, { skip: 'C:\\demos\\p2_repaired_dod_flash.dem' });
    filesExist.mockResolvedValueOnce([true, false]);
    expect(await t.repair.repairAndSplitQueuedDemo(p2)).toBe(false);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
    expect(order).toEqual(['grouping']);
    expect(t.demos.map((d) => d.name)).toEqual(['p1.dem', 'p2.dem']);
    expect(showToast).toHaveBeenCalledWith(expect.stringContaining('p2_repaired_dod_flash.dem is no longer next to it'), 'warning', 10000);
  });

  it('Add its repair of a copy already in the queue gives that copy the original\'s place in its group (#2081)', async () => {
    const [p1, p2, copy] = [demo('p1'), demo('p2'), demo('p2_repaired')];
    const order = [];
    const t = make([p1, p2, copy], order);
    expect(await t.repair.addQueuedRepair(p2, copy.path)).toBe(copy);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_repaired.dem']]);
    expect(t.demos).toEqual([p1, copy]);
  });

  it('Repair & Split gives the place to a first map\'s piece already queued before the scan of the others groups the queue', async () => {
    const [p1, p2, first] = [demo('p1'), demo('p2'), demo('p2_repaired_dod_anzio')];
    repairThenSplit.mockResolvedValue({
      result: { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [{}] },
      written: [{ path: first.path, index: 0 }, { path: 'C:\\demos\\p2_repaired_dod_flash.dem', index: 1 }],
    });
    const order = [];
    const t = make([p1, p2, first], order);
    expect(await t.repair.repairAndSplitQueuedDemo(p2)).toBe(true);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_repaired_dod_anzio.dem'], 'grouping']);
  });

  it('gives nothing back when the copy took no place, so a copy with a group of its own keeps it', async () => {
    const [p1, p2] = [demo('p1'), demo('p2')];
    h.result = { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [], percent_kept: 98.5, seconds_lost: 12 };
    const t = make([p1, p2], [], { drop: 'C:\\demos\\p2_repaired.dem' });
    t.replaceInGroup.mockReturnValue(false);
    expect(await t.repair.repairQueuedDemo(p2)).toBe(true);
    expect(t.replaceInGroup).toHaveBeenCalledTimes(1);
  });

  it('gives the group place back when the repaired demo leaves the queue before the swap', async () => {
    const [p1, p2] = [demo('p1'), demo('p2')];
    h.result = { verdict: 'repaired', written: 'C:\\demos\\p2_repaired.dem', holes: [], percent_kept: 98.5, seconds_lost: 12 };
    const order = [];
    const t = make([p1, p2], order, { drop: 'C:\\demos\\p2_repaired.dem' });
    expect(await t.repair.repairQueuedDemo(p2)).toBe(true);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_repaired.dem'], 'grouping', ['replace', 'p2_repaired.dem', 'p2.dem']]);
    expect(t.demos.map((d) => d.name)).toEqual(['p1.dem', 'p2.dem']);
  });
});
