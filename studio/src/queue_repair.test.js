import { describe, it, expect, vi, beforeEach } from 'vitest';

// That a running Repair or Repair & Split keeps its demo in the queue
// (#2137), and that a queued demo's repair remembers what it came to, for
// Highlight Details (#1974): from its row, and from a cut-off demo's Repair
// first before a batch or a preview (#2046, through setCutOffRepair). The
// repair itself is covered by repair_view.test.js and repair_split.test.js.
const h = vi.hoisted(() => ({ cutOffRepair: null }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), repairDemo: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn(() => 'Repaired and split') }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: (repair) => { h.cutOffRepair = repair; } }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
// Whose marks to use, when a queued copy's differ (queue_marks_question.js).
vi.mock('./themed_confirm_turn.js', () => ({ confirmInTurn: vi.fn(async () => 'queued'), waitMs: vi.fn() }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(),
  queueProgress: vi.fn(() => ({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 })),
}));

const { createQueueRepair } = await import('./queue_repair.js');
const { repairDemo, logFrontendEvent } = await import('./ipc_bridge.js');
const { listen } = await import('@tauri-apps/api/event');
const { repairThenSplit } = await import('./repair_split.js');
const { showToast } = await import('./toast.js');
const { confirmInTurn } = await import('./themed_confirm_turn.js');
const { queueProgress } = await import('./queue_progress.js');
const { DEMO_JOB, beginDemoJob, beginOutsideRepair, busyRemoveText, demoJobOf, holdDemoJobsForRescan } = await import('./queue_demo_jobs.js');
const { noteRepairFailed, noteRepairResult } = await import('./repair_status.js');
const { ALREADY_REPAIRING, repairError } = await import('./repair_error.js');
const { STRINGS } = await import('./strings.js');
const { fileNameOf } = await import('./path_display.js');

const damaged = { path: 'C:/demos/damaged.dem', name: 'damaged.dem', streaks: [] };

function queueRepair(scan = vi.fn()) {
  return createQueueRepair({
    getDemos: () => [damaged],
    removeDemo: vi.fn(),
    scan,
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
      scan: vi.fn(async () => { demos.push(written); return { ok: true, cancelled: false, added: [written.path] }; }),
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
    expect(demoJobOf(damaged)).toBe(DEMO_JOB.REPAIR_SPLIT);
    job.fail(new Error('test'));
    expect(await repair).toBe(false);
    expect(demoJobOf(damaged)).toBeNull();
  });

  it('keeps the demo from being removed while its Add its repair runs, and lets it go once that ends (#1735)', async () => {
    let end;
    const scan = vi.fn(() => new Promise((resolve) => { end = resolve; }));
    const adding = queueRepair(scan).addQueuedRepair(damaged, 'C:/demos/damaged_repaired.dem');
    await vi.waitFor(() => expect(scan).toHaveBeenCalled());
    expect(demoJobOf(damaged)).toBe(DEMO_JOB.REPAIR);
    end({ ok: true, cancelled: true, added: [] });
    expect(await adding).toBe(true);
    expect(demoJobOf(damaged)).toBeNull();
  });

  // The game's damaged-demo notice calls repairQueuedDemo directly, past
  // the row's buttons' check (queue_repair_hint.js isSplitting).
  it('refuses a repair while a split job of the demo runs, and registers nothing (#1735)', async () => {
    const endSplit = beginDemoJob(damaged.path, DEMO_JOB.SPLIT);
    try {
      expect(await queueRepair().repairQueuedDemo(damaged)).toBe(false);
      expect(repairDemo).not.toHaveBeenCalled();
      expect(logFrontendEvent).toHaveBeenCalledWith(expect.stringContaining('damaged.dem not repaired'));
      // The notice has no bar showing the split, so the refusal toasts too.
      expect(showToast).toHaveBeenCalledWith(
        "damaged.dem isn't repaired: it is being split or its maps are being added. Try again once that ends.", 'info', 8000);
      expect(demoJobOf(damaged)).toBe(DEMO_JOB.SPLIT);
    } finally {
      endSplit();
    }
    expect(demoJobOf(damaged)).toBeNull();
  });

  // The backend counts a repair as running only while it writes, and the
  // notice calls repairQueuedDemo past the row's own check.
  it("a second repair starts nothing while the first one's scan waits (#1735)", async () => {
    let end;
    const scan = vi.fn(() => new Promise((resolve) => { end = resolve; }));
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: 'C:/demos/damaged_repaired.dem', holes: [], percent_kept: 98, seconds_lost: 1 });
    const { repairQueuedDemo, repairAndSplitQueuedDemo, addQueuedRepair } = queueRepair(scan);
    const first = repairQueuedDemo(damaged);
    await vi.waitFor(() => expect(scan).toHaveBeenCalled());
    expect(await repairQueuedDemo(damaged)).toBe(ALREADY_REPAIRING);
    expect(await repairAndSplitQueuedDemo(damaged)).toBe(ALREADY_REPAIRING);
    expect(await addQueuedRepair(damaged, 'C:/demos/damaged_repaired.dem')).toBe(ALREADY_REPAIRING);
    expect(repairDemo).toHaveBeenCalledTimes(1);
    expect(repairThenSplit).not.toHaveBeenCalled();
    expect(scan).toHaveBeenCalledTimes(1);
    expect(showToast).toHaveBeenLastCalledWith(STRINGS.REPAIR.alreadyRunningFor('damaged.dem'), 'info', 8000);
    end({ ok: true, cancelled: true, added: [] });
    expect(await first).toBe(true);
    expect(demoJobOf(damaged)).toBeNull();
  });

  // The Demo Analyzer's or the Damaged Demos tab's: during its split the
  // backend no longer counts it as running.
  it('starts nothing while a Repair & Split of the file runs outside the queue', async () => {
    const endOutside = beginOutsideRepair('c:\\demos\\DAMAGED.dem');
    const { repairQueuedDemo, repairAndSplitQueuedDemo } = queueRepair();
    expect(await repairQueuedDemo(damaged)).toBe(ALREADY_REPAIRING);
    expect(await repairAndSplitQueuedDemo(damaged)).toBe(ALREADY_REPAIRING);
    expect(repairDemo).not.toHaveBeenCalled();
    expect(repairThenSplit).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenLastCalledWith(STRINGS.REPAIR.alreadyRunningFor('damaged.dem'), 'info', 8000);
    endOutside();
    repairDemo.mockRejectedValueOnce(new Error('test'));
    await repairQueuedDemo(damaged);
    expect(repairDemo).toHaveBeenCalledTimes(1);
  });

  it('names adding its repair in the remove refusal while Add its repair runs (#1735)', async () => {
    let end;
    const scan = vi.fn(() => new Promise((resolve) => { end = resolve; }));
    const adding = queueRepair(scan).addQueuedRepair(damaged, 'C:/demos/damaged_repaired.dem');
    await vi.waitFor(() => expect(scan).toHaveBeenCalled());
    expect(busyRemoveText([damaged])).toContain('its repair is added');
    end({ ok: true, cancelled: true, added: [] });
    await adding;
  });
});

describe('while Rescan Recent Sessions opens other sessions (#2262)', () => {
  it('a Repair, from the row or the game\'s damaged-demo notice, and a Repair & Split start nothing', async () => {
    const release = holdDemoJobsForRescan();
    try {
      const q = queueRepair();
      expect(await q.repairQueuedDemo(damaged)).toBe(false);
      expect(await q.repairAndSplitQueuedDemo(damaged)).toBe(false);
      expect(repairDemo).not.toHaveBeenCalled();
      expect(repairThenSplit).not.toHaveBeenCalled();
      expect(demoJobOf(damaged)).toBeNull();
    } finally {
      release();
    }
  });
});

// Repair & Split of a demo whose first map's piece, from an earlier split,
// is in the queue with work done on it since: the piece keeps its own, the
// notes are joined, and the log says what stayed behind (#2368).
describe("Repair & Split onto a piece already in the queue", () => {
  // Written again over a cut-short file, it is in the queue all the same.
  it.each([['already there', true], ['written again', false]])("keeps a piece's own work over the original's, joining the notes: %s", async (_, there) => {
    const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
    const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
    const lost = { ...player, kills: [[700, 7, 'Colt']], notes: 'not in the piece' };
    const older = { ...player, kills: [[800, 8, 'MP40']], notes: 'set aside with the original' };
    const original = {
      path: 'C:/demos/cut.dem', tickrate: 100, setAside: [older],
      streaks: [{ ...player, kills, curation: 'Skip', notes: 'from the original' }, lost],
    };
    const first = { index: 0, path: 'C:/demos/cut_repaired_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 };
    const second = { index: 1, path: 'C:/demos/cut_repaired_split2_anzio.dem', map: 'dod_anzio', seconds: 600, size_bytes: 1 };
    const own = { ...player, kills, curation: 'Keep', notes: 'my own' };
    const aside = { ...player, kills: [[500, 5, 'BAR']], notes: 'set aside by a rescan' };
    const piece = { path: first.path, map_name: 'dod_armory', tickrate: 100, streaks: [own], setAside: [aside] };
    const result = { verdict: 'repaired', written: 'C:/demos/cut_repaired.dem', holes: [{}], percent_kept: 98, seconds_lost: 1 };
    repairThenSplit.mockResolvedValueOnce({ result, written: [first, second], already: there ? [first] : [], leftOut: [] });
    const end = vi.fn();
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end, ms: () => 0 });
    const demos = [original, piece];
    const scan = vi.fn(async (_paths, { onAdded }) => { demos.push({ path: second.path, streaks: [] }); onAdded([second.path]); return { ok: true, cancelled: false, added: [second.path] }; });
    await createQueueRepair({
      getDemos: () => demos, removeDemo: vi.fn(), scan, getTakeIndex: () => ({}),
      refreshQueue: vi.fn(), renderQueue: vi.fn(),
    }).repairAndSplitQueuedDemo(original);
    expect(own.curation).toBe('Keep');
    expect(piece.setAside).toEqual([aside, lost, older]);
    expect(own.notes).toContain('my own');
    expect(own.notes).toContain('from the original');
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toContainEqual(expect.stringMatching(
      /cut_repaired_split1_armory\.dem was already in the queue and kept its own Review mark\. The split demo had: Review: Skip; /));
    expect(end.mock.calls.at(-1)[1]).toMatch(there ? /split it into 2; 1 map already split$/ : /: repaired 1 demo and split it into 2$/);
  });
});

// The question is asked with both rows still queued (queue_marks_question.js).
describe("Add its repair onto a queued copy whose marks differ from the original's (#1735)", () => {
  function setUp() {
    const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
    const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
    const original = { path: 'C:/demos/cut.dem', tickrate: 100, streaks: [{ ...player, kills, curation: 'Skip' }] };
    const own = { ...player, kills, curation: 'Keep' };
    const copy = { path: 'C:/demos/cut_repaired.dem', tickrate: 100, streaks: [own] };
    const q = { demos: [original, copy] };
    const { addQueuedRepair } = createQueueRepair({
      getDemos: () => q.demos, removeDemo: (d) => { q.demos = q.demos.filter((x) => x !== d); },
      scan: vi.fn(async () => ({ ok: true, cancelled: false, added: [] })),
      getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(), copies: { remember: vi.fn() },
    });
    return { original, own, copy, q, add: () => addQueuedRepair(original, copy.path) };
  }

  it("choosing the original's puts its mark on the copy", async () => {
    const { own, copy, q, add } = setUp();
    confirmInTurn.mockResolvedValueOnce('original');
    expect(await add()).toBe(copy);
    expect(q.demos).toEqual([copy]);
    expect(own.curation).toBe('Skip');
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toContainEqual(expect.stringContaining(
      "the damaged demo's work replaced the Review mark of cut_repaired.dem, as chosen. It had: Review: Keep"));
  });

  it('Cancel keeps both rows and says so', async () => {
    const { original, own, copy, q, add } = setUp();
    confirmInTurn.mockResolvedValueOnce(false);
    expect(await add()).toBe(true);
    expect(q.demos).toEqual([original, copy]);
    expect(own.curation).toBe('Keep');
    expect(showToast).toHaveBeenLastCalledWith(STRINGS.COVERED_DEMOS.marksCancelled('cut.dem'), 'warning', 10000);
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

  it('does not call a repair failed when one of the demo was already running, alone or with its split', async () => {
    const running = () => repairError({ message: 'x is already being repaired', already_running: true });
    const { app, repairQueuedDemo, repairAndSplitQueuedDemo } = make();
    repairDemo.mockRejectedValueOnce(running());
    expect(await repairQueuedDemo(demo)).toBe(ALREADY_REPAIRING);
    repairThenSplit.mockRejectedValueOnce(running());
    expect(await repairAndSplitQueuedDemo(demo)).toBe(ALREADY_REPAIRING);
    expect(showToast.mock.calls.map(([text, type]) => [text, type])).toEqual(Array(2).fill([STRINGS.REPAIR.alreadyRunningFor(fileNameOf(demo.path)), 'info']));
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
