import { describe, it, expect, vi, beforeEach } from 'vitest';

// Start Capture Batch's demo check, a split's progress, and that a running
// split keeps its demo in the queue (#2137). What a split does with the work
// is covered by split_carry.test.js, the row's bar by master-pane.spec.js.
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), demoSplitStatus: vi.fn(), demoRepairable: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
// Whose marks to use, when a queued piece's differ (queue_marks_question.js).
vi.mock('./themed_confirm_turn.js', () => ({ confirmInTurn: vi.fn(async () => 'queued'), waitMs: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(), queueProgress: vi.fn(() => ({})) }));

const { createQueueSplit, FIRST_MAP_LINES_MAX } = await import('./queue_split.js');
const { logFrontendEvent, splitDemoAuto } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { listen } = await import('@tauri-apps/api/event');
const { confirmInTurn } = await import('./themed_confirm_turn.js');
const { queueProgress } = await import('./queue_progress.js');
const { DEMO_JOB, beginDemoJob, busyRemoveText, demoJobOf, holdDemoJobsForRescan } = await import('./queue_demo_jobs.js');
const { JOB, jobOutcome } = await import('./queue_multimap.js');
const { STRINGS } = await import('./strings.js');

const demo = (name, maps, picked) => ({
  path: `C:/demos/${name}`,
  signon_maps: maps,
  streaks: [{ selected: picked }],
});

/** The queue's scan (queue_scan.js's scanFor): puts each path not queued yet
 *  in `demos`, as the row `rows` has for it when given. */
const scanInto = (demos, rows = []) => vi.fn(async (paths, { onAdded } = {}) => {
  const added = paths.filter((p) => !demos.some((d) => d.path === p));
  demos.push(...added.map((path) => rows.find((r) => r.path === path) ?? { path, streaks: [] }));
  if (added.length > 0) onAdded?.(added);
  return { ok: true, cancelled: false, added };
});

function queueSplit(demos, present = true, scan = vi.fn()) {
  const pickedDemosPresent = vi.fn(async () => present);
  const split = createQueueSplit({
    getDemos: () => demos,
    removeDemo: vi.fn(),
    scan,
    getTakeIndex: () => ({}),
    refreshQueue: vi.fn(),
    pickedDemosPresent,
  });
  return { ...split, pickedDemosPresent };
}

beforeEach(() => vi.clearAllMocks());

describe('captureDemosReady', () => {
  it('lets a batch with picks in a multi-map demo start, without asking or splitting', async () => {
    const { captureDemosReady, pickedDemosPresent } = queueSplit([demo('two.dem', ['dod_armory', 'dod_anzio'], true)]);
    const onProgress = vi.fn();
    expect(await captureDemosReady({ onProgress })).toBe(true);
    expect(pickedDemosPresent).toHaveBeenCalledWith({ onProgress });
    expect(splitDemoAuto).not.toHaveBeenCalled();
  });

  it('names each picked multi-map demo in the activity log, with the map captured and the maps left out', async () => {
    const { captureDemosReady } = queueSplit([
      demo('two.dem', ['dod_armory', 'dod_anzio'], true),
      demo('three.dem', ['dod_flash', 'dod_flash', 'dod_avalanche'], true),
      demo('again.dem', ['dod_flash', 'dod_flash', 'dod_flash'], true),
      demo('unpicked.dem', ['dod_armory', 'dod_anzio'], false),
      demo('one.dem', ['dod_anzio'], true),
    ]);
    await captureDemosReady();
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toEqual([
      '[capture] two.dem recorded 2 maps: capturing dod_armory only; dod_anzio is left out (split the demo to capture it)',
      '[capture] three.dem recorded 3 maps: capturing dod_flash only; dod_flash, dod_avalanche are left out (split the demo to capture them)',
      '[capture] again.dem recorded dod_flash 3 times: capturing the first only (split the demo to capture the rest)',
    ]);
  });

  it('counts them in one line when there are more than FIRST_MAP_LINES_MAX', async () => {
    const many = Array.from({ length: FIRST_MAP_LINES_MAX + 1 }, (_, i) => demo(`m${i}.dem`, ['dod_armory', 'dod_anzio'], true));
    const { captureDemosReady } = queueSplit(many);
    await captureDemosReady();
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toEqual([
      `[capture] Capturing only the first map of ${FIRST_MAP_LINES_MAX + 1} demos that recorded more than one map; split them to capture the maps after it`,
    ]);
  });

  it('logs nothing when no picked demo has more than one map', async () => {
    const { captureDemosReady } = queueSplit([demo('one.dem', ['dod_anzio'], true)]);
    expect(await captureDemosReady()).toBe(true);
    expect(logFrontendEvent).not.toHaveBeenCalled();
  });

  it('passes on a missing demo, and logs nothing for a batch that will not start', async () => {
    const { captureDemosReady } = queueSplit([demo('two.dem', ['dod_armory', 'dod_anzio'], true)], false);
    expect(await captureDemosReady()).toBe(false);
    expect(logFrontendEvent).not.toHaveBeenCalled();
  });
});

describe('splitting a queued demo', () => {
  it('shows the progress of the split of the file it started on, and of no other', async () => {
    const two = demo('progress.dem', ['dod_armory', 'dod_anzio'], false);
    const startedOn = two.path;
    // The row can point at another file before the split starts.
    listen.mockImplementationOnce(async () => {
      two.path = 'D:/moved/progress.dem';
      return () => {};
    });
    const show = vi.fn();
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show, end: vi.fn(), ms: () => 0 });
    let fail;
    splitDemoAuto.mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
    const update = vi.fn();
    const split = queueSplit([two]).splitQueuedDemo(two, { update });
    await vi.waitFor(() => expect(splitDemoAuto).toHaveBeenCalled());
    expect(splitDemoAuto).toHaveBeenCalledWith(startedOn, 60);
    const [name, onEvent] = listen.mock.lastCall;
    expect(name).toBe('split_progress');
    [show, update].forEach((mock) => mock.mockClear());
    const progress = { fraction: 0.5, stage: 'writing' };
    onEvent({ payload: { path: 'C:/demos/other.dem', progress } });
    expect(update).not.toHaveBeenCalled();
    onEvent({ payload: { path: 'c:\\demos\\PROGRESS.dem', progress } });
    expect(update).toHaveBeenCalledWith(progress);
    expect(show).toHaveBeenCalledTimes(1);
    fail(new Error('test'));
    await split;
  });

  it('keeps the demo from being removed while its split runs, and lets it go once the split ends (#2137)', async () => {
    listen.mockResolvedValueOnce(() => {});
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    let fail;
    splitDemoAuto.mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const { splitQueuedDemo } = queueSplit([two]);
    const split = splitQueuedDemo(two);
    await vi.waitFor(() => expect(splitDemoAuto).toHaveBeenCalled());
    expect(demoJobOf(two)).toBe(DEMO_JOB.SPLIT);
    fail(new Error('test'));
    expect(await split).toBe(false);
    expect(demoJobOf(two)).toBeNull();
  });

  it('keeps the demo from being removed while its Add its maps runs, refuses a Split meanwhile, and lets it go once that ends (#1735)', async () => {
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    let end;
    const scan = vi.fn(() => new Promise((resolve) => { end = resolve; }));
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const { addSplitPieces, splitQueuedDemo } = queueSplit([two], true, scan);
    const adding = addSplitPieces(two, ['two_split1_armory.dem', 'two_split2_anzio.dem']);
    await vi.waitFor(() => expect(scan).toHaveBeenCalled());
    expect(demoJobOf(two)).toBe(DEMO_JOB.SPLIT);
    expect(await splitQueuedDemo(two)).toBe(false);
    expect(splitDemoAuto).not.toHaveBeenCalled();
    end({ ok: true, cancelled: true, added: [] });
    expect(await adding).toBe(false);
    expect(demoJobOf(two)).toBeNull();
  });

  // The game's damaged-demo notice repairs through the job registry alone,
  // not the row's repair jobs (queue_repair_hint.js isRepairing).
  it('refuses Add its maps while a repair registered only as the demo\'s job runs (#1735)', async () => {
    const scan = vi.fn();
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const { addSplitPieces } = queueSplit([two], true, scan);
    const endRepair = beginDemoJob(two.path, DEMO_JOB.REPAIR);
    try {
      expect(await addSplitPieces(two, ['two_split1_armory.dem', 'two_split2_anzio.dem'])).toBe(false);
      expect(scan).not.toHaveBeenCalled();
      expect(logFrontendEvent).toHaveBeenCalledWith(expect.stringContaining('Add its maps for two.dem not started'));
      expect(demoJobOf(two)).toBe(DEMO_JOB.REPAIR);
    } finally {
      endRepair();
    }
  });

  // A demo with a connection stall is repaired whole, so its Split is not
  // greyed out as a damaged demo's is.
  it('refuses a Split while a repair of the demo waits for its scan, says why, and reads as busy (#1735)', async () => {
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const { splitQueuedDemo } = queueSplit([two]);
    const endRepair = beginDemoJob(two.path, DEMO_JOB.REPAIR);
    try {
      expect(jobOutcome(await splitQueuedDemo(two))).toBe(JOB.BUSY);
      expect(splitDemoAuto).not.toHaveBeenCalled();
      expect(showToast).toHaveBeenCalledWith(STRINGS.MAIN.queueSplitBusyRepair('two.dem'), 'info', 8000);
      expect(demoJobOf(two)).toBe(DEMO_JOB.REPAIR);
    } finally {
      endRepair();
    }
  });

  it('names adding its maps in the remove refusal while Add its maps runs (#1735)', async () => {
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    let end;
    const scan = vi.fn(() => new Promise((resolve) => { end = resolve; }));
    const two = { ...demo('two.dem', ['dod_armory', 'dod_anzio'], false), name: 'two.dem' };
    const { addSplitPieces } = queueSplit([two], true, scan);
    const adding = addSplitPieces(two, ['two_split1_armory.dem', 'two_split2_anzio.dem']);
    await vi.waitFor(() => expect(scan).toHaveBeenCalled());
    expect(busyRemoveText([two])).toContain('its maps are added');
    end({ ok: true, cancelled: true, added: [] });
    await adding;
  });

  // A map under a minute isn't written; the toast and the queue's line
  // say so rather than reading as every map written (#2368).
  it('names a map it left out in its toast and its done line', async () => {
    listen.mockResolvedValueOnce(() => {});
    const end = vi.fn();
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end, ms: () => 0 });
    splitDemoAuto.mockResolvedValueOnce({
      written: [{ index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 }],
      left_out: [{ index: 1, map: 'dod_anzio', seconds: 12 }],
      cancelled: false,
    });
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const demos = [two];
    const { splitQueuedDemo } = queueSplit(demos, true, scanInto(demos));
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(showToast).toHaveBeenCalledWith(
      'Split two.dem into 1 demo: two_split1_armory.dem. Left out 1 map under a minute, still in two.dem: dod_anzio (12.0 s).',
      'warning', 6000);
    expect(end.mock.calls.at(-1)[1]).toMatch(/: split 1 demo; 1 map under a minute left out$/);
  });

  // An older build's split left a piece of the first map: Split writes only
  // the missing map, and the piece already there is scanned and named like
  // one just written, so the queue never gets a second copy of it (#2368).
  it('scans a piece already there from an earlier split, and says so', async () => {
    listen.mockResolvedValueOnce(() => {});
    const end = vi.fn();
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end, ms: () => 0 });
    const first = { index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 };
    const second = { index: 1, path: 'C:/demos/two_split2_anzio.dem', map: 'dod_anzio', seconds: 600, size_bytes: 1 };
    splitDemoAuto.mockResolvedValueOnce({ written: [second], already: [first], left_out: [], cancelled: false });
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const demos = [two];
    const scan = scanInto(demos);
    const { splitQueuedDemo } = createQueueSplit({
      getDemos: () => demos, removeDemo: vi.fn(), scan, getTakeIndex: () => ({}), refreshQueue: vi.fn(),
      pickedDemosPresent: vi.fn(async () => true),
    });
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(scan.mock.calls[0][0]).toEqual([first.path, second.path]);
    expect(showToast).toHaveBeenCalledWith('Split two.dem into 2 demos: two_split1_armory.dem, two_split2_anzio.dem'
      + '; two_split1_armory.dem was already there from an earlier split', 'success', 6000);
    expect(end.mock.calls.at(-1)[1]).toMatch(/: split 1 demo; 1 map already split$/);
  });

  // That piece may be in the queue too, with work done on it since: the
  // original's work fills in only what the piece's highlight lacks, and the
  // log says what stayed behind (#2368).
  it("keeps a queued piece's own work over the original's, joining the notes", async () => {
    listen.mockResolvedValueOnce(() => {});
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    const first = { index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 };
    const second = { index: 1, path: 'C:/demos/two_split2_anzio.dem', map: 'dod_anzio', seconds: 600, size_bytes: 1 };
    splitDemoAuto.mockResolvedValueOnce({ written: [second], already: [first], left_out: [], cancelled: false });
    const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
    const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
    const two = {
      ...demo('two.dem', ['dod_armory', 'dod_anzio'], false), tickrate: 100,
      streaks: [{ ...player, kills, curation: 'Skip', notes: 'from the original', selected: false }],
    };
    const own = { ...player, kills, curation: 'Keep', notes: 'my own', selected: true };
    const piece = { path: first.path, map_name: 'dod_armory', tickrate: 100, streaks: [own] };
    const demos = [two, piece];
    const { splitQueuedDemo } = createQueueSplit({
      getDemos: () => demos, removeDemo: vi.fn(), scan: scanInto(demos), getTakeIndex: () => ({}), refreshQueue: vi.fn(),
      pickedDemosPresent: vi.fn(async () => true),
    });
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(confirmInTurn).toHaveBeenCalledTimes(1);
    expect(own).toMatchObject({ curation: 'Keep', selected: true });
    expect(own.notes).toContain('my own');
    expect(own.notes).toContain('from the original');
    const lines = logFrontendEvent.mock.calls.map((c) => c[0]);
    expect(lines).toContainEqual(expect.stringMatching(
      /^\[split\] .*two_split1_armory\.dem was already in the queue and kept its own Review mark\. The split demo had: Review: Skip; /));
    expect(showToast).toHaveBeenLastCalledWith(expect.stringContaining('a piece already in the queue kept its own work'), 'warning', 10000);
  });

  describe("onto a queued piece whose marks differ from the original's (#1735)", () => {
    const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
    const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
    const files = ['two_split1_armory.dem', 'two_split2_anzio.dem'];

    function setUp() {
      queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
      const two = { ...demo('two.dem', ['dod_armory', 'dod_anzio'], false), tickrate: 100, streaks: [{ ...player, kills, curation: 'Skip', notes: 'old' }] };
      const own = { ...player, kills, curation: 'Keep', notes: 'new', clipName: 'ace' };
      const q = { demos: [two, { path: `C:/demos/${files[0]}`, map_name: 'dod_armory', tickrate: 100, streaks: [own] }] };
      const { addSplitPieces, splitQueuedDemo } = createQueueSplit({
        getDemos: () => q.demos, removeDemo: (d) => { q.demos = q.demos.filter((x) => x !== d); },
        scan: (...args) => scanInto(q.demos)(...args), getTakeIndex: () => ({}), refreshQueue: vi.fn(), pickedDemosPresent: vi.fn(),
      });
      return { two, own, q, add: () => addSplitPieces(two, files), split: () => splitQueuedDemo(two) };
    }

    it("choosing the original's puts its marks there, fills in from the piece's, joins the notes and says what it replaced", async () => {
      const { two, own, q, add } = setUp();
      confirmInTurn.mockResolvedValueOnce('original');
      expect(await add()).toBe(true);
      expect(q.demos).not.toContain(two);
      expect(own).toMatchObject({ curation: 'Skip', notes: 'old / new', clipName: 'ace' });
      expect(logFrontendEvent.mock.calls.map((c) => c[0])).toContainEqual(expect.stringMatching(
        /^\[split\] .*the split demo's work replaced the Review mark of two_split1_armory\.dem, as chosen\. It had: Review: Keep; /));
      expect(showToast).toHaveBeenLastCalledWith(expect.stringContaining('it replaced what a piece already in the queue had, as you chose'), 'success', 10000);
    });

    it('Cancel keeps both rows and their marks, takes out what the scan added, and says so', async () => {
      const { two, own, q, add } = setUp();
      const before = [...q.demos];
      confirmInTurn.mockResolvedValueOnce(false);
      expect(jobOutcome(await add())).toBe(JOB.CANCELLED);
      expect(q.demos).toEqual(before);
      expect([own.curation, two.streaks[0].curation]).toEqual(['Keep', 'Skip']);
      expect(showToast).toHaveBeenLastCalledWith(STRINGS.COVERED_DEMOS.marksCancelled('two.dem'), 'warning', 10000);
    });

    it("a Split cancelled at the question isn't a failed one, so Split all counts it as cancelled", async () => {
      const { two, q, split } = setUp();
      listen.mockResolvedValueOnce(() => {});
      splitDemoAuto.mockResolvedValueOnce({ written: [], already: files.map((f, index) => ({ path: `C:/demos/${f}`, index })), left_out: [], cancelled: false });
      confirmInTurn.mockResolvedValueOnce(false);
      expect(jobOutcome(await split())).toBe(JOB.CANCELLED);
      expect(q.demos).toContain(two);
    });
  });

  // A cut-short file from an older split may be in the queue: the piece is
  // written again under its name, so its row keeps its work too (#2368).
  it('keeps the work of a queued piece it wrote again over a cut-short file, and says where that file went', async () => {
    listen.mockResolvedValueOnce(() => {});
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    const first = { index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 };
    splitDemoAuto.mockResolvedValueOnce({
      written: [first], already: [], cut_short: [{ path: first.path, kept: null }], left_out: [], cancelled: false,
    });
    const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
    const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
    const lost = { ...player, kills: [[700, 7, 'Colt']], notes: 'not in the piece' };
    const older = { ...player, kills: [[800, 8, 'MP40']], notes: 'set aside with the original' };
    const two = {
      ...demo('two.dem', ['dod_armory', 'dod_anzio'], false),
      streaks: [{ ...player, kills, curation: 'Skip' }, lost], setAside: [older],
    };
    const own = { ...player, kills, curation: 'Keep' };
    const aside = { ...player, kills: [[500, 5, 'BAR']], notes: 'set aside by a rescan' };
    const piece = { path: first.path, map_name: 'dod_armory', streaks: [own], setAside: [aside] };
    const demos = [two, piece];
    const { splitQueuedDemo } = queueSplit(demos, true, scanInto(demos));
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(own.curation).toBe('Keep');
    expect(piece.setAside).toEqual([aside, lost, older]);
    expect(showToast).toHaveBeenCalledWith('Split two.dem into 1 demo: two_split1_armory.dem'
      + '; the cut-short two_split1_armory.dem from an earlier split went to the Recycle Bin', 'success', 6000);
  });

  // A piece already there but not in the queue is scanned in fresh, and
  // takes the original's work as one just written does.
  it("puts the original's work on a piece already there that wasn't in the queue", async () => {
    listen.mockResolvedValueOnce(() => {});
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    const first = { index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 };
    splitDemoAuto.mockResolvedValueOnce({ written: [], already: [first], left_out: [], cancelled: false });
    const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
    const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
    const two = { ...demo('two.dem', ['dod_armory', 'dod_anzio'], false), streaks: [{ ...player, kills, curation: 'Skip' }] };
    const scanned = { ...player, kills, curation: 'Keep' };
    const demos = [two];
    const { splitQueuedDemo } = createQueueSplit({
      getDemos: () => demos, removeDemo: vi.fn(), getTakeIndex: () => ({}), refreshQueue: vi.fn(),
      scan: scanInto(demos, [{ path: first.path, map_name: 'dod_armory', streaks: [scanned] }]),
      pickedDemosPresent: vi.fn(async () => true),
    });
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(scanned.curation).toBe('Skip');
  });

  it('says done plainly when it wrote every map', async () => {
    listen.mockResolvedValueOnce(() => {});
    const end = vi.fn();
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end, ms: () => 0 });
    splitDemoAuto.mockResolvedValueOnce({
      written: [
        { index: 0, path: 'C:/demos/two_split1_armory.dem', map: 'dod_armory', seconds: 900, size_bytes: 1 },
        { index: 1, path: 'C:/demos/two_split2_anzio.dem', map: 'dod_anzio', seconds: 600, size_bytes: 1 },
      ],
      left_out: [],
      cancelled: false,
    });
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const demos = [two];
    const { splitQueuedDemo } = queueSplit(demos, true, scanInto(demos));
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(showToast).toHaveBeenCalledWith('Split two.dem into 2 demos: two_split1_armory.dem, two_split2_anzio.dem', 'success', 6000);
    expect(end.mock.calls.at(-1)[1]).toMatch(/: split 1 demo$/);
  });

  it('a second split of a demo already being split, whatever the case and slashes of its path, does nothing (#2065)', async () => {
    listen.mockResolvedValueOnce(() => {});
    queueProgress.mockReturnValueOnce({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 });
    let fail;
    splitDemoAuto.mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const sameFile = { ...two, path: 'C:\\Demos\\TWO.dem' };
    const { splitQueuedDemo } = queueSplit([two]);
    const split = splitQueuedDemo(two);
    await vi.waitFor(() => expect(splitDemoAuto).toHaveBeenCalled());
    expect(await splitQueuedDemo(sameFile)).toBe(false);
    expect(splitDemoAuto).toHaveBeenCalledTimes(1);
    fail(new Error('test'));
    await split;
  });

  it('starts nothing while Rescan Recent Sessions opens other sessions (#2262)', async () => {
    const two = demo('two.dem', ['dod_armory', 'dod_anzio'], false);
    const release = holdDemoJobsForRescan();
    try {
      expect(await queueSplit([two]).splitQueuedDemo(two)).toBe(false);
      expect(splitDemoAuto).not.toHaveBeenCalled();
      expect(demoJobOf(two)).toBeNull();
    } finally {
      release();
    }
  });
});
