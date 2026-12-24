import { describe, it, expect, vi, beforeEach } from 'vitest';

// A queued demo's repair remembers what it came to, for Highlight Details
// (#1974): from its row, and from a cut-off demo's Repair first before a
// batch or a preview (#2046, through setCutOffRepair).
const h = vi.hoisted(() => ({ cutOffRepair: null }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), repairDemo: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: (repair) => { h.cutOffRepair = repair; } }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn(), ms: () => 0 }),
}));

import { createQueueRepair } from './queue_repair.js';
import { repairDemo } from './ipc_bridge.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';

const demo = { path: 'C:/demos/a.dem', streaks: [] };

function make() {
  const app = {
    getDemos: () => [demo], removeDemo: vi.fn(), scan: vi.fn(), getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(),
  };
  return { app, ...createQueueRepair(app) };
}

describe("a queued demo's repair remembers what it came to (#1974)", () => {
  beforeEach(() => vi.clearAllMocks());

  it('remembers a repair from its row that threw as failed, and keeps the row', async () => {
    const err = new Error('the demo start does not read');
    repairDemo.mockRejectedValueOnce(err);
    const { app, repairQueuedDemo } = make();
    expect(await repairQueuedDemo(demo)).toBe(false);
    expect(noteRepairFailed).toHaveBeenCalledWith(demo.path, err);
    expect(noteRepairResult).not.toHaveBeenCalled();
    expect(app.removeDemo).not.toHaveBeenCalled();
  });

  it("remembers a cut-off demo's Repair first that threw as failed (#2046)", async () => {
    const err = new Error('locked');
    repairDemo.mockRejectedValueOnce(err);
    make();
    expect(await h.cutOffRepair(demo, vi.fn())).toBe(false);
    expect(noteRepairFailed).toHaveBeenCalledWith(demo.path, err);
  });

  it('remembers a refused repair', async () => {
    const result = { verdict: 'refused', reasons: ['x'], holes: [] };
    repairDemo.mockResolvedValueOnce(result);
    const { repairQueuedDemo } = make();
    expect(await repairQueuedDemo(demo)).toBe(false);
    expect(noteRepairResult).toHaveBeenCalledWith(demo.path, result);
  });
});
