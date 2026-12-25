import { describe, it, expect, vi, beforeEach } from 'vitest';

// A scan hands the demos it put in the queue to `beforeGrouping` before its
// match grouping runs, so a demo that stands in for another (a repair's)
// takes its place in its demo group before demo groups asks about the sets
// the grouping finds (#2081).
const h = vi.hoisted(() => ({ outcome: null }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ scanDirectory: async () => h.outcome, cancelScan: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn() }),
}));

import { createQueueScan } from './queue_scan.js';
import { demoOf } from './test_fixtures/recording_copies.js';

function make(queued, order) {
  const t = { demos: queued };
  t.scan = createQueueScan({
    getDemos: () => t.demos,
    setSelectedDemoIdx: vi.fn(),
    selectDemoAndRenderDetail: vi.fn(),
    updateDemoFooter: vi.fn(),
    markProjectDirty: vi.fn(),
    readScanWorkers: () => 1,
    offerIdenticalCopies: vi.fn(),
    persistAppSettings: vi.fn(),
    regroupMatches: async () => { order.push('grouping'); },
  });
  return t;
}

describe('a scan\'s beforeGrouping', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal('document', { querySelector: () => null });
  });

  it('is handed the demos the scan queued before the match grouping runs', async () => {
    const [p1, repaired] = [demoOf('p1', [1]), demoOf('p2_repaired', [2])];
    h.outcome = { demos: [repaired], unchanged: 0, copies: [], cancelled: false };
    const order = [];
    const t = make([p1], order);
    await t.scan.triggerAutoScan([repaired.path], {
      pickedFiles: true,
      beforeGrouping: (added) => order.push(added.map((d) => d.name)),
    });
    expect(order).toEqual([['p2_repaired.dem'], 'grouping']);
  });

  it('is not called by a scan that queued nothing', async () => {
    h.outcome = { demos: [], unchanged: 1, copies: [], cancelled: false };
    const order = [];
    const beforeGrouping = vi.fn();
    await make([demoOf('p1', [1])], order).scan.triggerAutoScan(['C:\\demos\\p1.dem'], { beforeGrouping });
    expect(beforeGrouping).not.toHaveBeenCalled();
    expect(order).toEqual([]);
  });

  // queue_swap.js keeps the original's group place after a Cancel Scan.
  it('is told when Cancel Scan stopped the scan', async () => {
    const repaired = demoOf('p2_repaired', [2]);
    h.outcome = { demos: [repaired], unchanged: 0, copies: [], cancelled: true };
    const beforeGrouping = vi.fn();
    await make([demoOf('p1', [1])], []).scan.scanFor([repaired.path], { pickedFiles: true, beforeGrouping });
    expect(beforeGrouping).toHaveBeenCalledWith([repaired], { cancelled: true });
  });
});
