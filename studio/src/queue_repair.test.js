import { describe, it, expect, vi, beforeEach } from 'vitest';

// That a running Repair or Repair & Split keeps its demo in the queue
// (#2137); the repair itself is covered by repair_view.test.js and
// repair_split.test.js.
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), repairDemo: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairResult: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(),
  queueProgress: vi.fn(() => ({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 })),
}));

const { createQueueRepair } = await import('./queue_repair.js');
const { repairDemo } = await import('./ipc_bridge.js');
const { repairThenSplit } = await import('./repair_split.js');
const { DEMO_JOB, demoJobOf } = await import('./queue_demo_jobs.js');

const damaged = { path: 'C:/demos/damaged.dem', name: 'damaged.dem', streaks: [] };

function queueRepair() {
  return createQueueRepair({
    getDemos: () => [damaged],
    removeDemo: vi.fn(),
    scan: vi.fn(),
    getTakeIndex: () => ({}),
    refreshQueue: vi.fn(),
    renderQueue: vi.fn(),
  });
}

/** A promise and the function that rejects it, for a job held running. */
function held() {
  let fail;
  const promise = new Promise((_, reject) => { fail = reject; });
  return { promise, fail };
}

beforeEach(() => vi.clearAllMocks());

describe('repairing a queued demo', () => {
  it('keeps the demo from being removed while its repair runs, and lets it go once the repair ends', async () => {
    const job = held();
    repairDemo.mockReturnValueOnce(job.promise);
    const repair = queueRepair().repairQueuedDemo(damaged);
    await vi.waitFor(() => expect(repairDemo).toHaveBeenCalled());
    expect(demoJobOf(damaged)).toBe(DEMO_JOB.REPAIR);
    job.fail(new Error('test'));
    expect(await repair).toBe(false);
    expect(demoJobOf(damaged)).toBeNull();
  });

  it('keeps the demo from being removed while its Repair & Split runs, and lets it go once that ends', async () => {
    const job = held();
    repairThenSplit.mockReturnValueOnce(job.promise);
    const repair = queueRepair().repairAndSplitQueuedDemo(damaged);
    await vi.waitFor(() => expect(repairThenSplit).toHaveBeenCalled());
    expect(demoJobOf(damaged)).toBe(DEMO_JOB.REPAIR);
    job.fail(new Error('test'));
    expect(await repair).toBe(false);
    expect(demoJobOf(damaged)).toBeNull();
  });
});
