import { describe, it, expect, vi, beforeEach } from 'vitest';

// Add its repair and Add its maps (#1735) with Highlight Details' damaged-demo
// warning wired, as in the app: it hears when a demo's "already split?" answer
// is forgotten, and a job that starts by dropping that answer must still run.
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), repairDemo: vi.fn(), filesExist: vi.fn(),
  demoSplitStatus: vi.fn(), demoRepairable: vi.fn(), cancelDemoRepair: vi.fn(), demosWithoutDirectory: vi.fn(),
}));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: vi.fn() }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70,
  nest: vi.fn(() => ({})),
  placed: vi.fn(() => ({})),
  queueProgress: vi.fn(() => ({ begin: vi.fn(() => 1), show: vi.fn(), end: vi.fn(), ms: vi.fn(() => 0) })),
}));
globalThis.document = { addEventListener: vi.fn(), querySelector: () => null };

const { createDetailDamageWarning } = await import('./detail_damage_warning.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { createQueueSplit } = await import('./queue_split.js');
const { splitStatus } = await import('./split_status.js');
const { runRepairJob, repairJobFor } = await import('./queue_repair_hint.js');
const { JOB, startSplit } = await import('./queue_multimap.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');

const demo = (name) => ({ path: `C:/demos/${name}`, name, streaks: [], signon_maps: ['dod_anzio', 'dod_flash'] });

/** A queue of `original` whose scan puts `adds` in. */
function queueOf(original, adds) {
  const q = { demos: [original] };
  return Object.assign(q, {
    getDemos: () => q.demos,
    removeDemo: (d) => { q.demos = q.demos.filter((x) => x !== d); },
    scan: async (_paths, opts = {}) => {
      q.demos.push(...adds);
      opts.onAdded?.(adds.map((d) => d.path));
      return { ok: true, cancelled: false, added: adds.map((d) => d.path) };
    },
    getTakeIndex: () => ({}), refreshQueue: () => {}, renderQueue: () => {},
  });
}

// What Highlight Details hears, in place of the lines it would draw anew.
const told = vi.fn();
splitStatus.onForgotten(told);

beforeEach(() => {
  vi.clearAllMocks();
  createDetailDamageWarning({ getHandlers: () => ({}) });
});

describe("a queued demo's saved files added while Highlight Details' warning listens (#1735)", () => {
  it('Add its repair puts the repair in its place', async () => {
    const original = demo('damaged.dem');
    const repaired = demo('damaged_repaired.dem');
    const q = queueOf(original, [repaired]);
    const { rowHandlers } = createQueueRepair(q);
    expect(await runRepairJob(original, (d) => rowHandlers.addRepair(d, repaired.path))).toBe(repaired);
    expect(q.demos).toEqual([repaired]);
    expect(repairJobFor(original.path)).toBeNull();
    expect(told).not.toHaveBeenCalled();
    expect(logFrontendEvent).not.toHaveBeenCalledWith(expect.stringContaining('TypeError'));
  });

  it('Add its maps puts the pieces in its place', async () => {
    const original = demo('two.dem');
    const pieces = [demo('two_split1_anzio.dem'), demo('two_split2_flash.dem')];
    const q = queueOf(original, pieces);
    const { addSplitPieces } = createQueueSplit(q);
    expect(await startSplit(original, (d) => addSplitPieces(d, pieces.map((p) => p.name)))).toBe(JOB.DONE);
    expect(q.demos).toEqual(pieces);
    // Told now, the pane would draw its line anew over the running job's.
    expect(told).not.toHaveBeenCalled();
  });

  it.each([
    ['every piece is gone, so the scan fails', { ok: false }],
    ['a piece is gone', { ok: true, cancelled: false, added: [] }],
  ])('tells the pane to look again when %s', async (_what, result) => {
    const original = demo('two.dem');
    const q = { ...queueOf(original, []), scan: async () => result };
    const { addSplitPieces } = createQueueSplit(q);
    await startSplit(original, (d) => addSplitPieces(d, ['two_split1_anzio.dem']));
    expect(q.getDemos()).toEqual([original]);
    expect(told.mock.calls).toEqual([[original.path]]);
  });

  it('tells nobody when Cancel Scan kept the row: its pieces are still there', async () => {
    const original = demo('two.dem');
    const q = { ...queueOf(original, []), scan: async () => ({ ok: true, cancelled: true }) };
    const { addSplitPieces } = createQueueSplit(q);
    await startSplit(original, (d) => addSplitPieces(d, ['two_split1_anzio.dem']));
    expect(told).not.toHaveBeenCalled();
  });
});
