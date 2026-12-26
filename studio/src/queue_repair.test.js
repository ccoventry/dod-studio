import { describe, it, expect, vi, beforeEach } from 'vitest';

// That a running Repair or Repair & Split keeps its demo in the queue
// (#2137), and that a queued demo's repair remembers what it came to, for
// Highlight Details (#1974): from its row, and from a cut-off demo's Repair
// first before a batch or a preview (#2046, through setCutOffRepair). The
// repair itself is covered by repair_view.test.js and repair_split.test.js.
const h = vi.hoisted(() => ({ cutOffRepair: null }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), repairDemo: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: (repair) => { h.cutOffRepair = repair; } }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(),
  queueProgress: vi.fn(() => ({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 })),
}));

const { createQueueRepair } = await import('./queue_repair.js');
const { repairDemo } = await import('./ipc_bridge.js');
const { listen } = await import('@tauri-apps/api/event');
const { repairThenSplit } = await import('./repair_split.js');
const { showToast } = await import('./toast.js');
const { DEMO_JOB, demoJobOf } = await import('./queue_demo_jobs.js');
const { noteRepairFailed, noteRepairResult } = await import('./repair_status.js');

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

  it('keeps work the repaired demo has no highlight for with the repaired demo (#1972)', async () => {
    const aside = { player_index: 1, kills: [[100, 1, 'K98']], notes: 'n' };
    const original = { ...damaged, streaks: [], setAside: [aside] };
    const written = { path: 'C:/demos/damaged_repaired.dem', name: 'damaged_repaired.dem', streaks: [] };
    const demos = [original];
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: written.path, holes: [], percent_kept: 98, seconds_lost: 1 });
    await createQueueRepair({
      getDemos: () => demos,
      removeDemo: () => demos.splice(0, 1),
      scan: vi.fn(async () => { demos.push(written); }),
      getTakeIndex: () => ({}),
      refreshQueue: vi.fn(),
      renderQueue: vi.fn(),
    }).repairQueuedDemo(original);
    expect(written.setAside).toEqual([aside]);
    expect(showToast).toHaveBeenLastCalledWith(expect.stringContaining('stay with damaged_repaired.dem'), 'warning', 10000);
  });

  it("shows the progress of the repair of the file it started on, and of no other", async () => {
    const job = held();
    repairDemo.mockReturnValueOnce(job.promise);
    const update = vi.fn();
    const repair = queueRepair().repairQueuedDemo(damaged, { update });
    await vi.waitFor(() => expect(repairDemo).toHaveBeenCalled());
    const [name, onEvent] = listen.mock.calls[0];
    expect(name).toBe('repair_progress');
    update.mockClear();
    const progress = { phase: 'searching', fraction: 0.5 };
    onEvent({ payload: { path: 'C:/demos/other.dem', progress } });
    expect(update).not.toHaveBeenCalled();
    onEvent({ payload: { path: damaged.path, progress } });
    expect(update).toHaveBeenCalledWith(progress);
    job.fail(new Error('test'));
    await repair;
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

const demo = { path: 'C:/demos/a.dem', streaks: [] };

function make() {
  const app = {
    getDemos: () => [demo], removeDemo: vi.fn(), scan: vi.fn(), getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(),
  };
  return { app, ...createQueueRepair(app) };
}

describe("a queued demo's repair remembers what it came to (#1974)", () => {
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
