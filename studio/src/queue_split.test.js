import { describe, it, expect, vi, beforeEach } from 'vitest';

// Start Capture Batch's demo check, and that a running split keeps its demo
// in the queue (#2137); the split itself is covered by master-pane.spec.js
// and split_carry.test.js.
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), demoSplitStatus: vi.fn(), demoRepairable: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(), queueProgress: vi.fn(() => ({})) }));

const { createQueueSplit, FIRST_MAP_LINES_MAX } = await import('./queue_split.js');
const { logFrontendEvent, splitDemoAuto } = await import('./ipc_bridge.js');
const { listen } = await import('@tauri-apps/api/event');
const { queueProgress } = await import('./queue_progress.js');
const { DEMO_JOB, beginDemoJob, busyRemoveText, demoJobOf } = await import('./queue_demo_jobs.js');

const demo = (name, maps, picked) => ({
  path: `C:/demos/${name}`,
  signon_maps: maps,
  streaks: [{ selected: picked }],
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
