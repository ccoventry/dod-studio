import { describe, it, expect, vi, beforeEach } from 'vitest';
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
import { createTakeRenders } from './render_takes.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const TAKES = [{ key: 'a', folder: 'D:/a' }, { key: 'b', folder: 'D:/b' }];
const row = (id, key, status, more = {}) => ({ id, take_key: key, take_folder: `D:/${key}`, status, ...more });

const payloadFor = (folders) => ({ render_directories: folders, export_directories: ['E:/'], codec: 'h264' });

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
    queueRenderBatch: vi.fn(async ({ render_directories: folders, codec }) => {
      const found = onDisk.filter((key) => folders.includes(`D:/${key}`));
      found.filter((key) => !list.some((job) => job.take_key === key))
        .forEach((key) => list.push(row(next++, key, rendered.includes(key) ? 'Finished' : 'Queued', { codec })));
      return { total: found.length, clears: 1, batches_ended: 2, cancels: 3 };
    }),
    startQueuedRender: vi.fn(async () => {}),
  };
  return { ipc, list };
}

const statuses = (list) => Object.fromEntries(list.map((job) => [job.take_key, job.status]));

function setUp(options = {}, { answer = false, running = false, payload = payloadFor } = {}) {
  const { ipc, list } = backend(options);
  // It runs from its first row on.
  const batch = { running: () => running || batch.add.mock.calls.length > 0, add: vi.fn(), refused: vi.fn() };
  const confirm = vi.fn(async () => answer);
  const wait = vi.fn(async () => {});
  return { ipc, list, batch, confirm, wait, ...createTakeRenders({ payloadFor: payload, confirm, batch, ipc, wait }) };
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

  it('other takes waiting in the list are not started unasked', async () => {
    const jobs = () => [row(1, 'a', 'Queued'), row(2, 'other', 'Queued'), row(3, 'other', 'Queued'), row(4, 'third', 'Queued')];
    const called = setUp({ jobs: jobs() });
    expect(await called.render([TAKES[0]])).toBe(false);
    expect(called.confirm.mock.calls[0][0]).toBe(S.othersWaiting(2));
    expect(called.ipc.queueRenderBatch).not.toHaveBeenCalled();
    expect(called.isStarting('a')).toBe(false);

    const only = setUp({ jobs: jobs() }, { answer: 'only' });
    expect(await only.render([TAKES[0]])).toBe(true);
    expect(statuses(only.list)).toEqual({ a: 'Queued', other: 'Cancelled', third: 'Cancelled' });

    const all = setUp({ jobs: jobs() }, { answer: 'all' });
    expect(await all.render([TAKES[0]])).toBe(true);
    expect(statuses(all.list)).toEqual({ a: 'Queued', other: 'Queued', third: 'Queued' });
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

  it('a scan that is running is waited for', async () => {
    const { ipc, wait, render } = setUp();
    ipc.queueRenderBatch.mockImplementationOnce(async () => { throw new Error('A scan for takes is already running'); });
    expect(await render(TAKES)).toBe(true);
    expect(ipc.queueRenderBatch).toHaveBeenCalledTimes(2);
    expect(wait).toHaveBeenCalledWith(500);
  });

  it('does nothing when a render setting has to be put right first', async () => {
    const { ipc, render } = setUp({}, { payload: () => null });
    expect(await render(TAKES)).toBe(false);
    expect(ipc.queueRenderBatch).not.toHaveBeenCalled();
  });

  it('asks for an export folder first', async () => {
    const { ipc, render } = setUp({}, { payload: () => ({ export_directories: [] }) });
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
