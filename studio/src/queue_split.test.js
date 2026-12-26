import { describe, it, expect, vi, beforeEach } from 'vitest';

// Start Capture Batch's demo check, a split's progress, and that a running
// split keeps its demo in the queue (#2137). What a split does with the work
// is covered by split_carry.test.js, the row's bar by master-pane.spec.js.
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), demoSplitStatus: vi.fn(), demoRepairable: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(), queueProgress: vi.fn(() => ({})) }));

const { createQueueSplit, FIRST_MAP_LINES_MAX } = await import('./queue_split.js');
const { logFrontendEvent, splitDemoAuto } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { listen } = await import('@tauri-apps/api/event');
const { queueProgress } = await import('./queue_progress.js');
const { DEMO_JOB, demoJobOf } = await import('./queue_demo_jobs.js');

const demo = (name, maps, picked) => ({
  path: `C:/demos/${name}`,
  signon_maps: maps,
  streaks: [{ selected: picked }],
});

function queueSplit(demos, present = true) {
  const pickedDemosPresent = vi.fn(async () => present);
  const split = createQueueSplit({
    getDemos: () => demos,
    removeDemo: vi.fn(),
    scan: vi.fn(),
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
      demo('unpicked.dem', ['dod_armory', 'dod_anzio'], false),
      demo('one.dem', ['dod_anzio'], true),
    ]);
    await captureDemosReady();
    expect(logFrontendEvent.mock.calls.map((c) => c[0])).toEqual([
      '[capture] two.dem recorded 2 maps: capturing dod_armory only; dod_anzio is left out (split the demo to capture it)',
      '[capture] three.dem recorded 3 maps: capturing dod_flash only; dod_flash, dod_avalanche are left out (split the demo to capture them)',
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
    const { splitQueuedDemo } = queueSplit([two]);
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
    const scan = vi.fn();
    const { splitQueuedDemo } = createQueueSplit({
      getDemos: () => [two], removeDemo: vi.fn(), scan, getTakeIndex: () => ({}), refreshQueue: vi.fn(),
      pickedDemosPresent: vi.fn(async () => true),
    });
    expect(await splitQueuedDemo(two)).toBe(true);
    expect(scan.mock.calls[0][0]).toEqual([first.path, second.path]);
    expect(showToast).toHaveBeenCalledWith('Split two.dem into 2 demos: two_split1_armory.dem, two_split2_anzio.dem'
      + '; two_split1_armory.dem was already there from an earlier split', 'success', 6000);
    expect(end.mock.calls.at(-1)[1]).toMatch(/: split 1 demo; 1 already split$/);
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
    const { splitQueuedDemo } = queueSplit([two]);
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
});
