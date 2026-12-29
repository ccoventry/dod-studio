import { describe, it, expect, vi, beforeEach } from 'vitest';

// Repairing a grouped demo part keeps the part in its group (#2081): the
// repaired demo takes the original's place inside the scan that adds it,
// before that scan's match grouping would ask to group the parts again.
const h = vi.hoisted(() => ({ result: null }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), repairDemo: async () => h.result }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn(() => 'Repaired and split') }));
vi.mock('./repair_status.js', () => ({ noteRepairResult: vi.fn() }));
vi.mock('./repair_carry.js', () => ({ repairCarryReport: () => ({ log: [], toast: null }) }));
vi.mock('./split_carry.js', async (orig) => ({
  ...(await orig()), matchSplitHighlights: () => ({ carried: [], joined: [], setAside: [], holder: null }), carryReport: () => ({ log: [], toast: null }),
  keepQueuedPieceWork: (result) => result,
}));
vi.mock('./set_aside_work.js', () => ({ applyMatchedWork: () => new Map() }));
vi.mock('./take_index.js', () => ({ renameUidsInTakeIndex: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn(), ms: () => 0 }),
}));

import { createQueueRepair } from './queue_repair.js';
import { repairThenSplit } from './repair_split.js';

const demo = (name) => ({ path: `C:\\demos\\${name}.dem`, name: `${name}.dem`, file_key: `key-${name}`, streaks: [] });

function make(queued, order) {
  const t = { demos: queued, replaceInGroup: vi.fn((gone, copy) => order.push(['replace', gone.name, copy.name])) };
  t.repair = createQueueRepair({
    getDemos: () => t.demos,
    removeDemo: (d) => { t.demos = t.demos.filter((x) => x !== d); },
    replaceDemos: (demos) => { t.demos = demos; },
    // The scan queues the new demos, runs the hook, then its grouping.
    // A demo queued already is not scanned again.
    scan: async (paths, { beforeGrouping }) => {
      const added = paths.filter((p) => !t.demos.some((d) => d.path === p)).map((path) => demo(path.replace(/^.*\\|\.dem$/g, '')));
      t.demos.push(...added);
      beforeGrouping?.(added);
      order.push('grouping');
      return true;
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
});
