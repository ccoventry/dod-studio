import { describe, it, expect, vi, beforeEach } from 'vitest';
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), cancelRenderJobs: vi.fn(), getRenderJobs: vi.fn(), queueRenderBatch: vi.fn(), removeRenderJobs: vi.fn(),
  resetRenderJobs: vi.fn(), setRenderJobCodec: vi.fn(), startQueuedRender: vi.fn(),
}));
import { createTakeRenders } from './render_takes.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const TAKES = [{ key: 'a', folder: 'D:/a' }, { key: 'b', folder: 'D:/b' }];
const row = (id, key, status, more = {}) => ({ id, take_key: key, take_folder: `D:/${key}`, status, ...more });

const payload = (folders, codec = 'h264') => ({ render_directories: folders, export_directories: ['E:/'], codec });
const payloadsFor = (folders) => [payload(folders)];

/** A render list that works as the backend's does: `onDisk` are the takes a scan finds,
 *  those in `rendered` come back Finished. */
function backend({ jobs = [], onDisk = ['a', 'b'], rendered = [] } = {}) {
  const list = [...jobs];
  let next = 100;
  const each = (ids, status) => list.forEach((job) => { if (ids.includes(job.id)) job.status = status; });
  const ipc = {
    getRenderJobs: vi.fn(async () => list.map((job) => ({ ...job }))),
    removeRenderJobs: vi.fn(async (ids) => { ids.forEach((id) => list.splice(list.findIndex((job) => job.id === id), 1)); }),
    cancelRenderJobs: vi.fn(async (ids) => each(ids, 'Cancelled')),
    resetRenderJobs: vi.fn(async (ids) => each(ids, 'Queued')),
    setRenderJobCodec: vi.fn(async (id, codec) => { Object.assign(list.find((job) => job.id === id), { codec_id: codec, codec }); }),
    queueRenderBatch: vi.fn(async ({ render_directories: folders, codec }) => {
      const found = onDisk.filter((key) => folders.includes(`D:/${key}`));
      found.filter((key) => !list.some((job) => job.take_key === key))
        .forEach((key) => list.push(row(next++, key, rendered.includes(key) ? 'Finished' : 'Queued', { codec_id: codec, codec })));
      return { total: found.length, clears: 1, batches_ended: 2, cancels: 3 };
    }),
    startQueuedRender: vi.fn(async () => {}),
  };
  return { ipc, list };
}

const statuses = (list) => Object.fromEntries(list.map((job) => [job.take_key, job.status]));

function setUp(options = {}, { answer = false, running = false, payloads = payloadsFor } = {}) {
  const { ipc, list } = backend(options);
  // It runs from its first row on.
  const batch = { running: () => batch.on || batch.add.mock.calls.length > 0, on: running, add: vi.fn(), refused: vi.fn() };
  const confirm = vi.fn(async () => answer);
  const wait = vi.fn(async () => {});
  return { ipc, list, batch, confirm, wait, ...createTakeRenders({ payloadsFor: payloads, confirm, batch, ipc, wait }) };
}

describe('rendering the takes of a few clips', () => {
  beforeEach(() => showToast.mockClear());

  it('queues their own folders and hands them to whatever renders already', async () => {
    const { ipc, batch, confirm, render } = setUp();
    expect(await render(TAKES)).toBe(true);
    expect(ipc.queueRenderBatch.mock.calls[0][0].render_directories).toEqual(['D:/a', 'D:/b']);
    expect(ipc.removeRenderJobs).not.toHaveBeenCalled();
    expect(ipc.resetRenderJobs).not.toHaveBeenCalled();
    expect(confirm).not.toHaveBeenCalled();
    expect(batch.add).toHaveBeenCalledWith([100, 101]);
    expect(ipc.startQueuedRender).toHaveBeenCalledWith({ handoff: true, clearsSeen: 1, endsSeen: 2, cancelsSeen: 3 });
  });

  it('a take rendered before is rendered with the codec chosen now', async () => {
    const { list, render } = setUp({
      jobs: [row(1, 'a', 'Finished', { codec: 'prores' }), row(2, 'b', 'Error', { codec: 'prores' }), row(4, 'other', 'Cancelled', { codec: 'prores' })],
      rendered: ['a'],
    });
    await render(TAKES);
    expect(list.filter((job) => job.status === 'Queued').map((job) => [job.take_key, job.codec])).toEqual([['a', 'h264'], ['b', 'h264']]);
    expect(list.find((job) => job.id === 4)).toMatchObject({ status: 'Cancelled', codec: 'prores' });
  });

  it("a take that waits since an earlier scan is queued afresh, for its codec and its clip's name", async () => {
    const jobs = [row(1, 'a', 'Queued', { codec: 'prores' }), row(2, 'b', 'Queued', { codec_id: 'source_copy' })];
    const { ipc, list, batch, render } = setUp({ jobs });
    expect(await render(TAKES)).toBe(true);
    expect(ipc.removeRenderJobs.mock.calls).toEqual([[[1, 2]]]);
    // Skip is picked on the row itself, so it stays on.
    expect(list.map((job) => [job.id, job.take_key, job.codec])).toEqual([[100, 'a', 'h264'], [101, 'b', 'source_copy']]);
    expect(batch.add).toHaveBeenCalledWith([100, 101]);
  });

  it('Skip stays on for a take whose video is there already, and one that lost it is rendered with the rest', async () => {
    const jobs = [row(1, 'a', 'Queued', { codec_id: 'source_copy' })];
    const again = setUp({ jobs, rendered: ['a'] });
    expect(await again.render([TAKES[0]])).toBe(true);
    expect(again.list).toEqual([expect.objectContaining({ take_key: 'a', status: 'Queued', codec: 'source_copy' })]);

    const lost = setUp({ jobs });
    lost.ipc.setRenderJobCodec.mockImplementationOnce(async () => { throw new Error('no sound'); });
    expect(await lost.render(TAKES)).toBe(true);
    expect(lost.ipc.startQueuedRender).toHaveBeenCalledTimes(1);
    expect(showToast).toHaveBeenLastCalledWith(S.SKIP_LOST, 'warning', 8000);
  });

  it('a row a running batch has in hand is left to it', async () => {
    const { ipc, render } = setUp({ jobs: [row(1, 'a', 'Queued')] }, { running: true });
    expect(await render([TAKES[0]])).toBe(true);
    expect(ipc.removeRenderJobs).not.toHaveBeenCalled();
  });

  it('takes with payloads of their own are queued with those, and started together', async () => {
    const { ipc, list, render } = setUp({}, { payloads: ([a, b]) => [payload([a], 'copy'), payload([b])] });
    ipc.queueRenderBatch.mockImplementationOnce(async (asked) => {
      list.push(row(50, 'a', 'Queued', { codec: asked.codec }));
      return { total: 1, clears: 7, batches_ended: 8, cancels: 9 };
    });
    expect(await render(TAKES)).toBe(true);
    expect(list.map((job) => [job.take_key, job.codec])).toEqual([['a', 'copy'], ['b', 'h264']]);
    expect(ipc.startQueuedRender.mock.calls).toEqual([[{ handoff: true, clearsSeen: 7, endsSeen: 8, cancelsSeen: 9 }]]);
  });

  it('called off at the second question, a take that waited before still waits, on Skip if it was', async () => {
    // Also one whose video is there already, whose row comes back as Finished.
    for (const rendered of [[], ['a']]) {
      const now = setUp({ jobs: [row(1, 'a', 'Queued', { codec_id: 'source_copy' })], rendered });
      const queue = now.ipc.queueRenderBatch.getMockImplementation();
      now.ipc.queueRenderBatch.mockImplementationOnce(queue).mockImplementationOnce(async (asked) => {
        now.list.push(row(2, 'other', 'Queued'));
        return queue(asked);
      });
      expect(await now.render([TAKES[0]])).toBe(false);
      expect(statuses(now.list)).toEqual({ other: 'Queued', a: 'Queued' });
      expect(now.list.find((job) => job.take_key === 'a').codec).toBe('source_copy');
    }
  });

  it('other takes waiting in the list are not started unasked', async () => {
    const jobs = () => [row(1, 'a', 'Queued'), row(2, 'other', 'Queued'), row(3, 'other', 'Queued'), row(4, 'third', 'Queued')];
    const called = setUp({ jobs: jobs() });
    expect(await called.render([TAKES[0]])).toBe(false);
    expect(called.confirm.mock.calls[0][0]).toBe(S.othersWaiting(2));
    expect(called.ipc.startQueuedRender).not.toHaveBeenCalled();
    // Its row was there before, so it stays.
    expect(statuses(called.list)).toEqual({ a: 'Queued', other: 'Queued', third: 'Queued' });
    expect(called.isStarting('a')).toBe(false);

    const only = setUp({ jobs: jobs() }, { answer: 'only' });
    expect(await only.render([TAKES[0]])).toBe(true);
    expect(statuses(only.list)).toEqual({ a: 'Queued', other: 'Cancelled', third: 'Cancelled' });

    const all = setUp({ jobs: jobs() }, { answer: 'all' });
    expect(await all.render([TAKES[0]])).toBe(true);
    expect(statuses(all.list)).toEqual({ a: 'Queued', other: 'Queued', third: 'Queued' });
  });

  it('a render called off takes its own new row out of the list again, and is logged as that', async () => {
    const now = setUp({ jobs: [row(1, 'other', 'Queued')] });
    expect(await now.render([TAKES[0]])).toBe(false);
    expect(statuses(now.list)).toEqual({ other: 'Queued' });
    expect(logFrontendEvent.mock.calls.at(-1)[0]).toBe(S.RENDER_CALLED_OFF_LOG);
    // Also when a batch started while the question was up.
    const late = setUp({ jobs: [row(1, 'other', 'Queued')] });
    late.confirm.mockImplementationOnce(async () => { late.batch.on = true; return false; });
    expect(await late.render([TAKES[0]])).toBe(false);
    expect(statuses(late.list)).toEqual({ other: 'Queued' });
  });

  it('called off at the second question, what the first look added goes too', async () => {
    const now = setUp({ jobs: [row(1, 'b', 'Error')] });
    const queue = now.ipc.queueRenderBatch.getMockImplementation();
    now.ipc.queueRenderBatch.mockImplementationOnce(queue).mockImplementationOnce(async (payload) => {
      now.list.push(row(2, 'other', 'Queued'));
      return queue(payload);
    });
    expect(await now.render(TAKES)).toBe(false);
    expect(now.confirm).toHaveBeenCalledTimes(1);
    expect(statuses(now.list)).toEqual({ other: 'Queued' });
  });

  it('a take with no files left keeps its row and is said not to be found', async () => {
    const now = setUp({ jobs: [row(1, 'a', 'Finished')], onDisk: [] });
    expect(await now.render([TAKES[0]])).toBe(false);
    expect(statuses(now.list)).toEqual({ a: 'Finished' });
    expect(showToast).toHaveBeenCalledWith(S.renderNotFound(1, 1), 'warning', 8000);
    const two = setUp({ jobs: [row(1, 'a', 'Finished'), row(2, 'b', 'Finished')], onDisk: ['b'] });
    expect(await two.render(TAKES)).toBe(true);
    expect(showToast).toHaveBeenLastCalledWith(S.renderNotFound(1, 2), 'warning', 8000);
    expect(statuses(two.list)).toEqual({ b: 'Queued' });
  });

  it('takes a scan adds while this waits for it are asked about too', async () => {
    const now = setUp({}, { answer: 'only' });
    now.ipc.queueRenderBatch.mockImplementationOnce(async () => {
      now.list.push(row(1, 'other', 'Queued'), row(2, 'third', 'Queued'));
      throw new Error('A scan for takes is already running');
    });
    expect(await now.render([TAKES[0]])).toBe(true);
    expect(now.confirm.mock.calls[0][0]).toBe(S.othersWaiting(2));
    expect(statuses(now.list)).toEqual({ a: 'Queued', other: 'Cancelled', third: 'Cancelled' });
  });

  it('asks again about takes that joined after a yes', async () => {
    const now = setUp({ jobs: [row(1, 'other', 'Queued')] }, { answer: 'all' });
    now.confirm.mockImplementationOnce(async () => { now.list.push(row(2, 'third', 'Queued')); return 'all'; });
    expect(await now.render([TAKES[0]])).toBe(true);
    expect(now.confirm).toHaveBeenCalledTimes(2);
  });

  it('an answer given after a batch started cancels nothing', async () => {
    const now = setUp({ jobs: [row(1, 'other', 'Queued')] }, { answer: 'only' });
    now.confirm.mockImplementationOnce(async () => {
      now.list[0].status = 'Rendering';
      now.batch.on = true;
      return 'only';
    });
    expect(await now.render([TAKES[0]])).toBe(true);
    expect(now.ipc.cancelRenderJobs).not.toHaveBeenCalled();
  });

  it("a take rendered while the question was up isn't rendered twice", async () => {
    const now = setUp({ jobs: [row(1, 'a', 'Queued'), row(2, 'other', 'Queued')] }, { answer: 'all' });
    now.confirm.mockImplementationOnce(async () => {
      Object.assign(now.list[0], { status: 'Finished', history: [{ started_unix_ms: Date.now() + 1 }] });
      return 'all';
    });
    expect(await now.render([TAKES[0]])).toBe(true);
    expect(now.ipc.resetRenderJobs).not.toHaveBeenCalled();
    expect(now.ipc.removeRenderJobs).not.toHaveBeenCalled();
    // The other one was asked for too.
    expect(now.batch.add).toHaveBeenCalledWith([2]);
    expect(now.ipc.startQueuedRender).toHaveBeenCalledTimes(1);
  });

  it('nothing found leaves the other takes waiting, and asks nothing', async () => {
    const now = setUp({ jobs: [row(1, 'other', 'Queued')], onDisk: [] }, { answer: 'only' });
    expect(await now.render(TAKES)).toBe(false);
    expect(now.confirm).not.toHaveBeenCalled();
    expect(statuses(now.list)).toEqual({ other: 'Queued' });
  });

  it('a refused queue leaves the ended row in the list', async () => {
    const now = setUp({ jobs: [row(1, 'a', 'Error')] });
    now.ipc.queueRenderBatch.mockImplementation(async () => { throw new Error('A scan for takes is already running'); });
    expect(await now.render([TAKES[0]])).toBe(false);
    expect(statuses(now.list)).toEqual({ a: 'Error' });
  });

  it('asks nothing while a batch renders the others anyway', async () => {
    const waiting = { jobs: [row(1, 'other', 'Queued')] };
    const { confirm, render } = setUp(waiting, { running: true });
    expect(await render(TAKES)).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('two presses queue one after another, and a second on the same take does nothing', async () => {
    const { ipc, isStarting, render } = setUp();
    let free;
    const queue = ipc.queueRenderBatch.getMockImplementation();
    ipc.queueRenderBatch.mockImplementationOnce(async (payload) => {
      await new Promise((done) => { free = done; });
      return queue(payload);
    });
    const onChange = vi.fn();
    const first = render([TAKES[0]], onChange);
    expect(isStarting('a')).toBe(true);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(await render([TAKES[0]])).toBe(false);
    const second = render([TAKES[1]]);
    await vi.waitFor(() => expect(free).toBeTruthy());
    expect(ipc.queueRenderBatch).toHaveBeenCalledTimes(1);
    free();
    expect(await Promise.all([first, second])).toEqual([true, true]);
    expect(ipc.queueRenderBatch).toHaveBeenCalledTimes(2);
    expect(isStarting('a')).toBe(false);
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it('does nothing when a render setting has to be put right first', async () => {
    const { ipc, render } = setUp({}, { payloads: () => null });
    expect(await render(TAKES)).toBe(false);
    expect(ipc.queueRenderBatch).not.toHaveBeenCalled();
  });

  it('asks for an export folder first', async () => {
    const { ipc, render } = setUp({}, { payloads: () => [{ export_directories: [] }] });
    expect(await render(TAKES)).toBe(false);
    expect(ipc.queueRenderBatch).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith(STRINGS.RENDER.START_RENDER_NO_EXPORT_DIR_TITLE, 'error', 8000);
  });

  it("names how many takes weren't found", async () => {
    const some = setUp({ onDisk: ['b'] });
    expect(await some.render(TAKES)).toBe(true);
    expect(showToast).toHaveBeenCalledWith(S.renderNotFound(1, 2), 'warning', 8000);
    const none = setUp({ onDisk: [] });
    expect(await none.render(TAKES)).toBe(false);
    expect(none.ipc.startQueuedRender).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith(S.renderNotFound(2, 2), 'warning', 8000);
  });

  it('says why a render did not start, and the next one still can', async () => {
    const { ipc, batch, render } = setUp();
    ipc.startQueuedRender.mockImplementationOnce(async () => { throw new Error('no ffmpeg'); });
    expect(await render(TAKES)).toBe(false);
    expect(batch.refused).toHaveBeenCalled();
    expect(showToast.mock.calls.at(-1)[0]).toContain('no ffmpeg');
    expect(await render(TAKES)).toBe(true);
  });
});
