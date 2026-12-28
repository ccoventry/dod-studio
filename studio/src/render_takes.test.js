import { describe, it, expect, vi, beforeEach } from 'vitest';
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
import { createTakeRenders } from './render_takes.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const TAKES = [{ key: 'a', folder: 'D:/a' }, { key: 'b', folder: 'D:/b' }];

const payloadFor = () => ({ export_directories: ['E:/'] });

function backend({ jobs = [], total = 2 } = {}) {
  return {
    queueRenderBatch: vi.fn(async () => ({ total, clears: 1, batches_ended: 2, cancels: 3 })),
    getRenderJobs: vi.fn(async () => jobs),
    resetRenderJobs: vi.fn(async () => {}),
    startQueuedRender: vi.fn(async () => {}),
  };
}

describe('rendering the takes of a few clips', () => {
  beforeEach(() => showToast.mockClear());

  it('queues their own folders and starts them beside whatever renders already', async () => {
    const ipc = backend();
    const withFolders = (folders) => ({ ...payloadFor(), render_directories: folders });
    expect(await createTakeRenders({ payloadFor: withFolders, ipc })(TAKES)).toBe(true);
    expect(ipc.queueRenderBatch).toHaveBeenCalledWith({ render_directories: ['D:/a', 'D:/b'], export_directories: ['E:/'] });
    expect(ipc.resetRenderJobs).not.toHaveBeenCalled();
    expect(ipc.startQueuedRender).toHaveBeenCalledWith({ handoff: true, clearsSeen: 1, endsSeen: 2, cancelsSeen: 3 });
  });

  it('puts back in the queue the rows of theirs that had ended, and no others', async () => {
    const ipc = backend({ jobs: [
      { id: 1, take_key: 'a', status: 'Finished' }, { id: 2, take_key: 'b', status: 'Rendering' },
      { id: 3, take_key: 'b', status: 'Error' }, { id: 4, take_key: 'other', status: 'Cancelled' },
    ] });
    await createTakeRenders({ payloadFor, ipc })(TAKES);
    expect(ipc.resetRenderJobs).toHaveBeenCalledWith([1, 3]);
  });

  it('does nothing when a render setting has to be put right first', async () => {
    const ipc = backend();
    expect(await createTakeRenders({ payloadFor: () => null, ipc })(TAKES)).toBe(false);
    expect(ipc.queueRenderBatch).not.toHaveBeenCalled();
  });

  it('asks for an export folder first', async () => {
    const ipc = backend();
    expect(await createTakeRenders({ payloadFor: () => ({ export_directories: [] }), ipc })(TAKES)).toBe(false);
    expect(ipc.queueRenderBatch).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith(STRINGS.RENDER.START_RENDER_NO_EXPORT_DIR_TITLE, 'error', 8000);
  });

  it('says so when the takes are gone from the disk', async () => {
    const ipc = backend({ total: 0 });
    expect(await createTakeRenders({ payloadFor, ipc })(TAKES)).toBe(false);
    expect(ipc.startQueuedRender).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith(STRINGS.CLIPS_PAGE.renderNoneFound(2), 'warning', 8000);
  });

  it('says why a render did not start', async () => {
    const ipc = { ...backend(), startQueuedRender: vi.fn(async () => { throw new Error('no ffmpeg'); }) };
    expect(await createTakeRenders({ payloadFor, ipc })(TAKES)).toBe(false);
    expect(showToast.mock.calls.at(-1)[0]).toContain('no ffmpeg');
  });
});
