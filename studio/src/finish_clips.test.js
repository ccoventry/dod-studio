import { describe, it, expect, vi } from 'vitest';
import {
  finishCodecFor,
  finishFolders,
  jobInFolders,
  finishProgress,
  foldersLeftToRender,
  finishSkipReason,
  createFinishController,
  finishCodecsInUse,
  finishQueueWarning,
  renderPayloadFor,
  showFinishFailure,
} from './finish_clips.js';
import { STRINGS } from './strings.js';

describe('foldersLeftToRender', () => {
  const job = (take_folder, status) => ({ take_folder, status });

  it('leaves out a folder only once every job of it is finished', () => {
    const folders = ['D:\\cap\\b0', 'D:\\cap\\b1', 'D:\\cap\\b2'];
    const jobs = [
      job('D:\\cap\\b0\\take0000', 'Finished'),
      job('D:\\cap\\b1\\take0000', 'Finished'),
      job('D:\\cap\\b1\\take0000', 'Error'), // its second layer
    ];
    expect(foldersLeftToRender(folders, jobs)).toEqual(['D:\\cap\\b1', 'D:\\cap\\b2']);
    expect(foldersLeftToRender(folders, [])).toEqual(folders);
  });
});

describe('finishCodecsInUse', () => {
  it('lists each mode\'s finish codec only while finishing is on (#1853)', () => {
    const c = codecs({ video: 'hevc_nvenc', renderCodec: 'h264_nvenc' });
    expect(finishCodecsInUse({ enabled: true, codecs: c })).toEqual(['source_copy', 'hevc_nvenc', 'h264_nvenc']);
    expect(finishCodecsInUse({ enabled: false, codecs: c })).toEqual([]);
  });
});

describe('finishQueueWarning', () => {
  it('warns when a finish batch queues on NVENC above three renders at once', () => {
    expect(finishQueueWarning({ codec: 'hevc_nvenc', max_concurrent_renders: 6 }))
      .toBe(STRINGS.RENDER.nvencWarning(6));
    expect(finishQueueWarning({ codec: 'prores_422', max_concurrent_renders: 6 })).toBe('');
    expect(finishQueueWarning({ codec: 'h264_nvenc', max_concurrent_renders: 3 })).toBe('');
  });
});

const codecs = (overrides = {}) => ({
  obs: 'source_copy',
  video: 'render_tab',
  frames: 'render_tab',
  renderCodec: 'dnxhr',
  renderCustomArgs: '',
  ...overrides,
});

describe('finishCodecFor', () => {
  it('keeps an OBS take as captured by default', () => {
    expect(finishCodecFor('obs', codecs())).toEqual({ codec: 'source_copy', customArgs: '' });
  });

  it('uses the Render tab codec for "same as the Codec setting"', () => {
    expect(finishCodecFor('direct_to_video', codecs())).toEqual({ codec: 'dnxhr', customArgs: '' });
    expect(finishCodecFor('frame_sequence', codecs())).toEqual({ codec: 'dnxhr', customArgs: '' });
  });

  it('carries the Custom args only with the Render tab codec that owns them', () => {
    const c = codecs({ renderCodec: 'custom', renderCustomArgs: '-c:v mpeg4' });
    expect(finishCodecFor('frame_sequence', c)).toEqual({ codec: 'custom', customArgs: '-c:v mpeg4' });
    expect(finishCodecFor('obs', { ...c, obs: 'h264' })).toEqual({ codec: 'h264', customArgs: '' });
  });

  it('falls back to ProRes 422 when the Render tab has no codec', () => {
    expect(finishCodecFor('frame_sequence', codecs({ renderCodec: '' })).codec).toBe('prores_422');
    expect(finishCodecFor('frame_sequence', codecs({ renderCodec: 'prores' })).codec).toBe('prores');
  });

  it('picks each mode its own codec', () => {
    const c = codecs({ obs: 'h264_nvenc', video: 'prores', frames: 'h264' });
    expect(finishCodecFor('obs', c).codec).toBe('h264_nvenc');
    expect(finishCodecFor('direct_to_video', c).codec).toBe('prores');
    expect(finishCodecFor('frame_sequence', c).codec).toBe('h264');
  });

  it('never keeps a non-OBS take as captured — it has no sound of its own', () => {
    const c = codecs({ video: 'source_copy', frames: 'source_copy' });
    expect(finishCodecFor('direct_to_video', c).codec).toBe('dnxhr');
    expect(finishCodecFor('frame_sequence', c).codec).toBe('dnxhr');
  });

  it('treats an unknown or missing mode as a frame sequence', () => {
    expect(finishCodecFor(undefined, codecs({ frames: 'h264' })).codec).toBe('h264');
  });
});

describe('finishFolders', () => {
  it('keeps renderable takes once each and drops the rest', () => {
    const blocks = [
      { take_folder: 'D:\\cap\\s1\\demo_b0', renderable: true },
      { take_folder: 'D:\\cap\\s1\\demo_b1', renderable: false },
      { take_folder: 'd:/cap/s1/demo_b0/', renderable: true },
      { take_folder: 'D:\\cap\\s1\\demo_b2', renderable: true },
    ];
    expect(finishFolders(blocks)).toEqual(['D:\\cap\\s1\\demo_b0', 'D:\\cap\\s1\\demo_b2']);
  });

  it('copes with no blocks', () => {
    expect(finishFolders(undefined)).toEqual([]);
  });
});

describe('jobInFolders', () => {
  const folders = ['D:\\cap\\s1\\demo_b1'];

  it('matches the take0000 folder HLAE creates inside a block', () => {
    expect(jobInFolders({ take_folder: 'D:\\cap\\s1\\demo_b1\\take0000' }, folders)).toBe(true);
    expect(jobInFolders({ take_folder: 'D:\\cap\\s1\\demo_b1' }, folders)).toBe(true);
  });

  it('ignores case and slash direction, as Windows does', () => {
    expect(jobInFolders({ take_folder: 'd:/CAP/s1/demo_b1/take0000' }, folders)).toBe(true);
  });

  it('does not match a sibling whose name merely starts the same', () => {
    expect(jobInFolders({ take_folder: 'D:\\cap\\s1\\demo_b10\\take0000' }, folders)).toBe(false);
  });
});

describe('finishProgress', () => {
  it('counts only this finish\'s jobs', () => {
    const jobs = [
      { take_folder: 'D:\\a\\take0000', status: 'Finished' },
      { take_folder: 'D:\\b\\take0000', status: 'Rendering' },
      { take_folder: 'D:\\c\\take0000', status: 'Queued' },
      { take_folder: 'D:\\d\\take0000', status: 'Error' },
      { take_folder: 'D:\\other\\take0000', status: 'Finished' },
    ];
    expect(finishProgress(jobs, ['D:\\a', 'D:\\b', 'D:\\c', 'D:\\d'])).toEqual({
      total: 4, queued: 1, rendering: 1, finished: 1, failed: 1, cancelled: 0, done: 2,
    });
  });
});

describe('finishSkipReason', () => {
  const ok = { enabled: true, outcome: 'complete', folders: ['D:\\a'] };

  it('finishes a completed batch when switched on', () => {
    expect(finishSkipReason(ok)).toBeNull();
  });

  it('does nothing while switched off, whatever else is true', () => {
    expect(finishSkipReason({ ...ok, enabled: false })).toBe('off');
  });

  it('is never off for clips recorded finished, which only miss their sound (#1863)', () => {
    const finished = { ...ok, enabled: false, recordedFinished: true };
    expect(finishSkipReason(finished)).toBeNull();
    expect(finishSkipReason({ ...finished, outcome: 'cancelled' })).toBe('cancelled');
  });

  it('leaves a cancelled batch alone', () => {
    expect(finishSkipReason({ ...ok, outcome: 'cancelled' })).toBe('cancelled');
  });

  it('leaves a batch the app stopped alone too (#1685)', () => {
    expect(finishSkipReason({ ...ok, outcome: 'stopped' })).toBe('stopped');
  });

  it('needs at least one renderable take', () => {
    expect(finishSkipReason({ ...ok, folders: [] })).toBe('nothing');
    // Also when cancelled or stopped before the first clip, or in AGR mode:
    // "render the takes" would name takes that don't exist.
    expect(finishSkipReason({ ...ok, folders: [], outcome: 'cancelled' })).toBe('nothing');
    expect(finishSkipReason({ ...ok, folders: [], outcome: 'stopped' })).toBe('nothing');
  });

  it('stays out of a batch that rendered while capturing, cancelled or not', () => {
    expect(finishSkipReason({ ...ok, renderedWhileCapturing: true })).toBe('rendered_while_capturing');
    expect(finishSkipReason({ ...ok, outcome: 'cancelled', renderedWhileCapturing: true })).toBe('rendered_while_capturing');
  });
});

// ── The controller ───────────────────────────────────────────────────────────

function harness({ queueResult = 2, clears = 0 } = {}) {
  const calls = [];
  // The Render tab's list, as the last snapshot or a remove left it.
  const shown = { jobs: [] };
  const deps = {
    jobs: vi.fn(async () => shown.jobs),
    queue: vi.fn(async (payload) => { calls.push(['queue', payload]); return { total: queueResult, clears }; }),
    start: vi.fn(async (queued) => { calls.push(['start', queued]); }),
    remove: vi.fn(async (ids) => {
      calls.push(['remove', ids]);
      shown.jobs = shown.jobs.filter((one) => !ids.includes(one.id));
    }),
    inHand: vi.fn(() => false),
    wait: vi.fn(async () => {}),
    onWaiting: vi.fn(),
    onScanning: vi.fn(),
    onStarted: vi.fn(),
    onProgress: vi.fn(),
    onDone: vi.fn(),
    onRenderedElsewhere: vi.fn(),
    onFailed: vi.fn(),
    onNothingFound: vi.fn(),
  };
  const controller = createFinishController(deps);
  const { onJobsSnapshot } = controller;
  controller.onJobsSnapshot = (jobs) => {
    shown.jobs = jobs;
    onJobsSnapshot(jobs);
  };
  return { deps, calls, shown, controller };
}

const request = (folders) => ({ payload: { render_directories: folders, codec: 'prores' } });
const job = (id, folder, status, extra = {}) => ({ id, take_folder: `${folder}\\take0000`, status, ...extra });
const flush = () => new Promise((r) => setTimeout(r, 0));

describe('createFinishController', () => {
  it('queues and starts straight away when the Render tab is idle', async () => {
    const { deps, calls, controller } = harness();
    controller.onJobsSnapshot([]);
    controller.request(request(['D:\\a', 'D:\\b']));
    await flush();
    expect(calls.map((c) => c[0])).toEqual(['queue', 'start']);
    expect(deps.onStarted).toHaveBeenCalledWith(2);
  });

  const BUSY = 'A scan for takes is already running — wait for it to finish.';

  it('a scan that is running is waited for', async () => {
    const { deps, calls, controller } = harness();
    deps.queue.mockImplementationOnce(async () => { throw new Error(BUSY); });
    controller.request(request(['D:\\a']));
    await flush();
    expect(deps.wait).toHaveBeenCalledWith(500);
    expect(deps.onFailed).not.toHaveBeenCalled();
    expect(calls.map((c) => c[0])).toEqual(['queue', 'start']);
  });

  it('what a scan staged, or a render that started, while this waited is waited for in turn', async () => {
    for (const status of ['Queued', 'Rendering']) {
      const { deps, calls, controller } = harness();
      deps.queue.mockImplementationOnce(async () => { throw new Error(BUSY); });
      deps.wait.mockImplementationOnce(async () => controller.onJobsSnapshot([job('0', 'D:\\old', status)]));
      controller.request(request(['D:\\a']));
      await flush();
      expect(calls).toEqual([]);
      expect(deps.onWaiting).toHaveBeenCalledTimes(1);
      expect(deps.onFailed).not.toHaveBeenCalled();
      controller.onJobsSnapshot([job('0', 'D:\\old', 'Finished')]);
      await flush();
      expect(calls.map((c) => c[0])).toEqual(['queue', 'start']);
    }
  });

  it('says it is looking for the takes before the scan and not while it waits (#954)', async () => {
    const { deps, controller } = harness();
    controller.onJobsSnapshot([job('0', 'D:\mine', 'Rendering')]);
    controller.request(request(['D:\a']));
    await flush();
    expect(deps.onScanning).not.toHaveBeenCalled();
    controller.onJobsSnapshot([job('0', 'D:\mine', 'Finished')]);
    expect(deps.onScanning).toHaveBeenCalledTimes(1);
    await flush();
  });

  it('reports progress and then the end, once', async () => {
    const { deps, controller } = harness();
    controller.request(request(['D:\\a', 'D:\\b']));
    await flush();

    controller.onJobsSnapshot([job('0', 'D:\\a', 'Rendering'), job('1', 'D:\\b', 'Queued')]);
    expect(deps.onProgress).toHaveBeenLastCalledWith(expect.objectContaining({ total: 2, rendering: 1, done: 0 }));

    const final = [job('0', 'D:\\a', 'Finished'), job('1', 'D:\\b', 'Error')];
    controller.onJobsSnapshot(final);
    controller.onJobsSnapshot(final);
    expect(deps.onDone).toHaveBeenCalledTimes(1);
    expect(deps.onDone.mock.calls[0][0]).toMatchObject({ finished: 1, failed: 1, total: 2 });
    expect(controller.isActive()).toBe(false);
  });

  it('waits for a busy Render tab, then goes on its own', async () => {
    const { deps, calls, controller } = harness();
    controller.onJobsSnapshot([job('0', 'D:\\mine', 'Rendering')]);
    controller.request(request(['D:\\a']));
    await flush();
    expect(calls).toEqual([]);
    expect(deps.onWaiting).toHaveBeenCalled();

    controller.onJobsSnapshot([job('0', 'D:\\mine', 'Finished')]);
    await flush();
    expect(calls.map((c) => c[0])).toEqual(['queue', 'start']);
  });

  it('treats a staged, unstarted Render batch as busy', async () => {
    const { calls, controller } = harness();
    controller.onJobsSnapshot([job('0', 'D:\\mine', 'Queued')]);
    controller.request(request(['D:\\a']));
    await flush();
    expect(calls).toEqual([]);
  });

  // A Scan for Takes pressed in a batch's last second finds the batch's own take as well.
  it('a take of its own that a scan queued is not waited for, and is queued afresh', async () => {
    const { deps, calls, controller } = harness({ queueResult: 1 });
    controller.onJobsSnapshot([job('0', 'D:\\old', 'Queued'), job('1', 'D:\\a', 'Queued')]);
    controller.request(request(['D:\\a']));
    await flush();
    expect(calls).toEqual([]);
    expect(deps.onWaiting).toHaveBeenCalledTimes(1);

    controller.onJobsSnapshot([job('0', 'D:\\old', 'Cancelled'), job('1', 'D:\\a', 'Queued')]);
    await flush();
    expect(calls.map((c) => c[0])).toEqual(['remove', 'queue', 'start']);
    expect(deps.remove).toHaveBeenCalledWith(['1']);
  });

  it('renders its take though Cancel Queued cancelled the row a scan made of it', async () => {
    const { deps, calls, controller } = harness({ queueResult: 1 });
    controller.onJobsSnapshot([job('0', 'D:\\old', 'Queued'), job('1', 'D:\\a', 'Queued')]);
    controller.request(request(['D:\\a']));
    controller.onJobsSnapshot([job('0', 'D:\\old', 'Cancelled'), job('1', 'D:\\a', 'Cancelled')]);
    await flush();
    expect(calls.map((c) => c[0])).toEqual(['remove', 'queue', 'start']);
    expect(deps.remove).toHaveBeenCalledWith(['1']);
    expect(deps.onFailed).not.toHaveBeenCalled();
    // Its old row says Cancelled until the next snapshot: that is not this render's end.
    expect(deps.onDone).not.toHaveBeenCalled();
    expect(controller.isActive()).toBe(true);
  });

  it('leaves its take to somebody who is about to start it, and looks again after', async () => {
    const { deps, calls, controller } = harness({ queueResult: 1 });
    deps.inHand.mockImplementation(() => true);
    controller.onJobsSnapshot([job('1', 'D:\\a', 'Queued')]);
    controller.request(request(['D:\\a']));
    await flush();
    expect(calls).toEqual([]);
    expect(deps.onWaiting).toHaveBeenCalledTimes(1);
    // That Start was refused: the row still waits.
    deps.inHand.mockImplementation(() => false);
    controller.lookAgain();
    await flush();
    expect(calls.map((c) => c[0])).toEqual(['remove', 'queue', 'start']);
  });

  it('two batches whose takes a scan queued do not wait for each other', async () => {
    const { deps, calls, controller } = harness({ queueResult: 1 });
    controller.onJobsSnapshot([job('0', 'D:\\old', 'Rendering'), job('1', 'D:\\a', 'Queued'), job('2', 'D:\\b', 'Queued')]);
    controller.request(request(['D:\\a']));
    controller.request(request(['D:\\b']));
    controller.onJobsSnapshot([job('0', 'D:\\old', 'Finished'), job('1', 'D:\\a', 'Queued'), job('2', 'D:\\b', 'Queued')]);
    await flush();
    expect(deps.remove).toHaveBeenCalledWith(['1', '2']);
    expect(calls.filter((c) => c[0] === 'queue').map((c) => c[1].render_directories)).toEqual([['D:\\a']]);
  });

  it('a take rendered by hand while it waited is done, not queued again', async () => {
    const { deps, calls, controller } = harness();
    controller.onJobsSnapshot([job('0', 'D:\\a', 'Rendering')]);
    controller.request(request(['D:\\a']));
    controller.onJobsSnapshot([job('0', 'D:\\a', 'Finished')]);
    await flush();
    expect(calls).toEqual([]);
    // The batch that rendered it says its end, so the finish step doesn't.
    expect(deps.onRenderedElsewhere).toHaveBeenCalledWith(expect.objectContaining({ finished: 1, total: 1 }));
    expect(deps.onDone).not.toHaveBeenCalled();
    expect(controller.ownsJobs([job('0', 'D:\\a', 'Finished')])).toBe(false);
    expect(controller.isActive()).toBe(false);
  });

  it('leaves its takes to a Start that was answered but does not show in the list yet', async () => {
    const { deps, calls, shown, controller } = harness();
    const old = [job('1', 'D:\\a', 'Queued'), job('2', 'D:\\b', 'Queued')];
    deps.inHand.mockImplementation(() => true);
    controller.onJobsSnapshot(old);
    controller.request(request(['D:\\a', 'D:\\b']));
    deps.inHand.mockImplementation(() => false);
    let settled;
    deps.wait.mockImplementationOnce(() => new Promise((done) => { settled = done; }));
    controller.lookAgain();
    controller.onJobsSnapshot(old);
    await flush();
    expect(calls).toEqual([]);
    // It renders by now, though no snapshot said so.
    shown.jobs = [job('1', 'D:\\a', 'Rendering'), job('2', 'D:\\b', 'Queued')];
    settled();
    await flush();
    expect(calls).toEqual([]);
    controller.onJobsSnapshot([job('1', 'D:\\a', 'Finished'), job('2', 'D:\\b', 'Finished')]);
    await flush();
    expect(calls).toEqual([]);
    expect(deps.onRenderedElsewhere).toHaveBeenCalledTimes(1);
  });

  it('notices a Start made while it reads the list', async () => {
    const { deps, calls, controller } = harness({ queueResult: 1 });
    controller.onJobsSnapshot([job('1', 'D:\\a', 'Queued')]);
    deps.jobs.mockImplementationOnce(async () => {
      deps.inHand.mockImplementation(() => true);
      return [job('1', 'D:\\a', 'Queued')];
    });
    controller.request(request(['D:\\a']));
    await flush();
    expect(calls).toEqual([]);
    deps.inHand.mockImplementation(() => false);
    await controller.lookAgain();
    await flush();
    expect(calls.map((c) => c[0])).toEqual(['remove', 'queue', 'start']);
  });

  it('a take another batch finished during the scan is done, not a failure', async () => {
    const { deps, shown, controller } = harness({ queueResult: 1 });
    deps.queue.mockImplementationOnce(async () => {
      shown.jobs = [job('1', 'D:\\a', 'Finished')];
      return { total: 1, clears: 0 };
    });
    controller.request(request(['D:\\a']));
    await flush();
    expect(deps.start).not.toHaveBeenCalled();
    expect(deps.onRenderedElsewhere).toHaveBeenCalledTimes(1);
    expect(controller.isActive()).toBe(false);
  });

  it('a list cleared during the Start, or a Start refused, holds up no later batch', async () => {
    const { deps, calls, controller } = harness({ queueResult: 1 });
    deps.start.mockImplementationOnce(async () => {
      controller.onJobsSnapshot([job('1', 'D:\\a', 'Queued')]);
      controller.onJobsSnapshot([]);
    });
    controller.request(request(['D:\\a']));
    await flush();
    expect(controller.isActive()).toBe(false);

    deps.start.mockImplementationOnce(async () => { throw new Error('no'); });
    controller.request(request(['D:\\b']));
    controller.request(request(['D:\\c']));
    await flush();
    expect(deps.onFailed).toHaveBeenCalledTimes(1);
    expect(calls.filter((c) => c[0] === 'queue').at(-1)[1].render_directories).toEqual(['D:\\c']);
  });

  it('sorts takes by the request that waits for them, by block folder or a take in it', async () => {
    const { controller } = harness({ queueResult: 1 });
    const [first, second] = [request(['D:\\a', 'D:\\b']), request(['D:\\c'])];
    controller.onJobsSnapshot([job('0', 'D:\\old', 'Rendering')]);
    controller.request(first);
    controller.request(second);
    const sorted = {
      waiting: [{ payload: first.payload, folders: ['D:/a', 'D:\\b\\take0000'] }, { payload: second.payload, folders: ['D:/c'] }],
      rest: ['D:/old'],
    };
    const folders = ['D:/a', 'D:/old', 'D:/c', 'D:\\b\\take0000'];
    expect(controller.split(folders)).toEqual(sorted);
    controller.onJobsSnapshot([]);
    // The first is being queued: still the finish step's. Once started its rows are its own.
    expect(controller.split(folders)).toEqual(sorted);
    await flush();
    expect(controller.split(folders).waiting).toEqual([sorted.waiting[1]]);
  });

  it('leaves the end message to a batch that rendered other takes too', async () => {
    const { deps, controller } = harness({ queueResult: 1 });
    controller.request(request(['D:\\a']));
    await flush();
    controller.onJobsSnapshot([job('0', 'D:\\a', 'Rendering'), job('1', 'D:\\other', 'Rendering')]);
    const last = [job('0', 'D:\\a', 'Finished'), job('1', 'D:\\other', 'Finished')];
    controller.onJobsSnapshot(last);
    expect(deps.onRenderedElsewhere).toHaveBeenCalledWith(expect.objectContaining({ finished: 1, total: 1 }));
    expect(deps.onDone).not.toHaveBeenCalled();
    expect(controller.ownsJobs(last)).toBe(false);

    // One that only waited in it, and was cancelled, is counted in its end too.
    controller.request(request(['D:\\b']));
    await flush();
    controller.onJobsSnapshot([job('2', 'D:\\b', 'Rendering'), job('3', 'D:\\other', 'Queued')]);
    controller.onJobsSnapshot([job('2', 'D:\\b', 'Finished'), job('3', 'D:\\other', 'Cancelled')]);
    expect(deps.onRenderedElsewhere).toHaveBeenCalledTimes(2);
    expect(deps.onDone).not.toHaveBeenCalled();
  });

  it('runs a second batch only after the first has finished', async () => {
    const { calls, controller } = harness({ queueResult: 1 });
    controller.request(request(['D:\\a']));
    await flush();
    controller.request(request(['D:\\b']));
    await flush();
    expect(calls.filter((c) => c[0] === 'queue')).toHaveLength(1);

    controller.onJobsSnapshot([job('0', 'D:\\a', 'Finished')]);
    await flush();
    const queued = calls.filter((c) => c[0] === 'queue');
    expect(queued).toHaveLength(2);
    expect(queued[1][1].render_directories).toEqual(['D:\\b']);
  });

  it('counts a batch that ended before start replied', async () => {
    const { deps, controller } = harness({ queueResult: 1 });
    deps.start.mockImplementation(async () => {
      controller.onJobsSnapshot([job('0', 'D:\\a', 'Finished')]);
    });
    controller.request(request(['D:\\a']));
    await flush();
    expect(deps.onStarted).toHaveBeenCalledWith(1);
    expect(deps.onDone).toHaveBeenCalledTimes(1);
  });

  // #2023: the Start names the queue's Clear Queue count, so a clear in
  // between is refused as one.
  it('starts with the summary of its own queue', async () => {
    const { deps, controller } = harness({ queueResult: 2, clears: 5 });
    controller.request(request(['D:\\a']));
    await flush();
    expect(deps.start).toHaveBeenCalledWith({ total: 2, clears: 5 });
  });

  it('reports a failed queue and moves on', async () => {
    const { deps, controller } = harness();
    deps.queue.mockRejectedValueOnce('boom');
    controller.request(request(['D:\\a']));
    await flush();
    expect(deps.onFailed).toHaveBeenCalledWith('boom');
    expect(deps.start).not.toHaveBeenCalled();
    expect(controller.isActive()).toBe(false);
  });

  it('says so when the scan finds nothing', async () => {
    const { deps, controller } = harness({ queueResult: 0 });
    controller.request(request(['D:\\a']));
    await flush();
    expect(deps.onNothingFound).toHaveBeenCalled();
    expect(deps.start).not.toHaveBeenCalled();
  });

  it('keeps tracking while its rows have not shown up yet', async () => {
    const { controller } = harness();
    controller.request(request(['D:\\a']));
    await flush();
    controller.onJobsSnapshot([]);
    expect(controller.isActive()).toBe(true);
  });

  it('stops tracking quietly when every row is removed', async () => {
    const { deps, controller } = harness();
    controller.request(request(['D:\\a']));
    await flush();
    controller.onJobsSnapshot([job('0', 'D:\\a', 'Queued')]);
    controller.onJobsSnapshot([]);
    expect(deps.onDone).not.toHaveBeenCalled();
    expect(controller.isActive()).toBe(false);
  });

  it('owns the finished batch until one of its rows is reset', async () => {
    const { controller } = harness({ queueResult: 1 });
    controller.request(request(['D:\\a']));
    await flush();
    const done = [job('0', 'D:\\a', 'Finished')];
    controller.onJobsSnapshot(done);
    expect(controller.ownsJobs(done)).toBe(true);
    expect(controller.ownsJobs([...done, job('1', 'D:\\other', 'Finished')])).toBe(false);

    controller.onJobsSnapshot([job('0', 'D:\\a', 'Queued')]);
    expect(controller.ownsJobs(done)).toBe(false);
  });
});

describe('renderPayloadFor for clips recorded finished (#1863)', () => {
  it('is never held up by Custom with no arguments, which only a layer beside them would use', () => {
    const settings = {
      codecs: { obs: 'source_copy', video: 'render_tab', frames: 'render_tab', renderCodec: 'custom', renderCustomArgs: '' },
      renderFps: 300, maxConcurrent: 2, ffmpegPath: null,
    };
    const build = (recordedFinished) => renderPayloadFor(['T:/take'], 300, 'direct_to_video', {
      settings, exportDirs: ['E:/out'], recordedFinished,
    });
    expect(build(false)).toEqual({ skip: 'custom_args' });
    expect(build(true).payload).toMatchObject({ codec: 'prores_422', custom_codec_args: '' });
    settings.codecs.video = 'dnxhr';
    expect(build(true).payload.codec).toBe('dnxhr');
  });
});

describe('renderPayloadFor', () => {
  const settings = { renderFps: 300, codecs: codecs(), ffmpegPath: null, maxConcurrent: 1 };
  const opts = { settings, exportDirs: ['E:/out'] };

  it('names the rate the batch captured at, apart from the fps a frame take is read at (#2010)', () => {
    const { payload } = renderPayloadFor(['T:/take'], 120, 'direct_to_video', opts);
    expect(payload.fps).toBe(120);
    expect(payload.capture_fps).toBe(120);
  });

  it('names no capture rate when the batch has none', () => {
    const { payload } = renderPayloadFor(['T:/take'], undefined, 'direct_to_video', opts);
    expect(payload.fps).toBe(300);
    expect(payload).not.toHaveProperty('capture_fps');
  });
});

// #2023: a Clear Queue between the finish's queue and its Start.
describe('showFinishFailure', () => {
  const emptied = 'Clear Queue emptied the list before the batch started. Scan for Takes to queue the takes again.';

  it('is a warning saying the takes are kept when Clear Queue took them', () => {
    const show = vi.fn();
    const setStatus = vi.fn();
    showFinishFailure(emptied, setStatus, show);
    expect(show).toHaveBeenCalledWith(STRINGS.FINISH.CLEARED_TOAST, 'warning', 8000);
    expect(setStatus).toHaveBeenCalledWith(STRINGS.FINISH.CLEARED_STATUS);
  });

  it('is a warning for the batch stopping too', () => {
    const show = vi.fn();
    showFinishFailure(new Error('Clear Queue is stopping the render batch.'), () => {}, show);
    expect(show.mock.calls[0][1]).toBe('warning');
  });

  it('stays an error for anything else', () => {
    const show = vi.fn();
    const setStatus = vi.fn();
    const nothing = 'Nothing queued to render — scan for takes first.';
    showFinishFailure(nothing, setStatus, show);
    expect(show).toHaveBeenCalledWith(STRINGS.FINISH.failedToast(nothing), 'error', 8000);
    expect(setStatus).toHaveBeenCalledWith(STRINGS.FINISH.FAILED_STATUS);
  });
});
