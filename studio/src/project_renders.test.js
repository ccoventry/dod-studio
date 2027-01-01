import { describe, it, expect, vi } from 'vitest';
import { recordCapture } from './take_record.js';
import { rendersOf } from './take_renders.js';
import { createProjectRenders, knownTakeFolders } from './project_renders.js';

const finished = (started) => ({
  started_unix_ms: started, stream: 'all', codec: 'prores', fps: 60, outcome: 'finished',
  output_path: `D:/exports/clip_${started}.mov`, output_exists: true,
});

function setUp(states) {
  const index = { 's/b0': ['u'], 's/b1': ['v'], 'old/b0': ['w'] };
  recordCapture(index, 's/b0', { take_folder: 'D:/caps/s/b0' });
  recordCapture(index, 's/b1', { take_folder: 'D:/caps/s/b1' });
  let current = index;
  const markDirty = vi.fn();
  let handler = null;
  const io = {
    listen: (name, fn) => { if (name === 'render_take_finished') handler = fn; return Promise.resolve(() => {}); },
    fetchStates: vi.fn(async () => states),
    log: vi.fn(),
    now: () => 0,
  };
  const renders = createProjectRenders({ getTakeIndex: () => current, markDirty, noteGone: () => 0, io });
  return { index, renders, markDirty, io, fire: (payload) => handler({ payload }), swap: (next) => { current = next; } };
}

describe('knownTakeFolders', () => {
  it('lists only the takes whose folder the project recorded', () => {
    expect(knownTakeFolders(setUp([]).index)).toEqual([
      { takeKey: 's/b0', folder: 'D:/caps/s/b0' }, { takeKey: 's/b1', folder: 'D:/caps/s/b1' },
    ]);
  });
});

describe('a render finishing', () => {
  it('is recorded for a take the project knows, logged, and marks the project unsaved', () => {
    const { index, renders, markDirty, io, fire } = setUp([]);
    renders.startRecording();
    fire({ take_key: 's/b0', render: finished(5) });
    expect(rendersOf(index, 's/b0')).toHaveLength(1);
    expect(markDirty).toHaveBeenCalledTimes(1);
    expect(io.log.mock.calls[0][0]).toContain('s/b0');
  });

  it('keeps the fingerprint the backend took as the render finished (#1442)', () => {
    const { index, renders, fire } = setUp([]);
    renders.startRecording();
    fire({ take_key: 's/b0', render: finished(5), content_hash: 'beef' });
    expect(rendersOf(index, 's/b0')[0].content_hash).toBe('beef');
  });

  it('changes nothing for a take the project does not know, or a payload from an older backend', () => {
    const { renders, markDirty } = setUp([]);
    renders.noteFinished({ take_key: 'elsewhere/b0', render: finished(5) });
    renders.noteFinished({ take_key: 's/b0' });
    renders.noteFinished(undefined);
    expect(markDirty).not.toHaveBeenCalled();
  });
});

describe('opening a project', () => {
  it("picks up the take folders' finished renders it does not have yet", async () => {
    const { index, renders, markDirty, io } = setUp([
      { exists: true, renders: [finished(1), { ...finished(2), outcome: 'failed', output_path: '' }] },
      { exists: false, renders: [] },
    ]);
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 1, takeKeys: ['s/b0'], gone: 0 });
    expect(io.fetchStates).toHaveBeenCalledWith(['D:/caps/s/b0', 'D:/caps/s/b1']);
    expect(rendersOf(index, 's/b0').map((r) => r.started_unix_ms)).toEqual([1]);
    expect(markDirty).toHaveBeenCalledTimes(1);
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 0, takeKeys: [], gone: 0 });
    expect(markDirty).toHaveBeenCalledTimes(1);
  });

  it('picks up the video of a take Studio rendered and deleted', async () => {
    const { index, renders } = setUp([{ exists: false, renders: [finished(1)] }, { exists: false, renders: [] }]);
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 1, takeKeys: ['s/b0'], gone: 0 });
    expect(rendersOf(index, 's/b0')).toHaveLength(1);
  });

  it("leaves out a video that can't be a render of the take as it is now (#2365)", async () => {
    const { index, renders, markDirty } = setUp([
      { exists: true, renders: [{ ...finished(1), may_be_its_render: false }] },
      { exists: true, renders: [{ ...finished(2), may_be_its_render: true }] },
    ]);
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 1, takeKeys: ['s/b1'], gone: 0 });
    expect(rendersOf(index, 's/b0')).toEqual([]);
    expect(markDirty).toHaveBeenCalledTimes(1);
  });

  it("leaves out a video whose render began before the clip's session, of a take that is gone too", async () => {
    const began = new Date(2026, 10, 7, 4, 31, 8).getTime();
    const { index, renders } = setUp([
      { exists: false, renders: [{ ...finished(began - 60000), may_be_its_render: true }, finished(began + 60000)] },
      { exists: true, renders: [finished(began - 1)] },
    ]);
    const clip = (key) => recordCapture(index, key, { take_folder: `D:/caps/session_20261107_043108/${key}`, captured_at: began + 300000 });
    ['s/b0', 's/b1'].forEach(clip);
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 1, takeKeys: ['s/b0'], gone: 0 });
    expect(rendersOf(index, 's/b0').map((render) => render.started_unix_ms)).toEqual([began + 60000]);
  });

  it('keeps one begun after the batch when the PC reads the session in another time zone since', async () => {
    const named = new Date(2026, 10, 7, 4, 31, 8).getTime();
    const ended = named - 3600000;
    const { index, renders } = setUp([{ exists: true, renders: [finished(ended + 1)] }, { exists: false, renders: [] }]);
    recordCapture(index, 's/b0', { take_folder: 'D:/caps/session_20261107_043108/b0', captured_at: ended });
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 1, takeKeys: ['s/b0'], gone: 0 });
  });

  it("a HUD's own video is picked up but does not render its take", async () => {
    const hud = { ...finished(3), stream: 'hud:hudcolor' };
    const alone = setUp([{ exists: true, renders: [hud] }, { exists: false, renders: null }]);
    expect(await alone.renders.pickUpTakeFolderRenders()).toEqual({ added: 1, takeKeys: [], gone: 0 });
    expect(rendersOf(alone.index, 's/b0')).toHaveLength(1);
    const both = setUp([{ exists: true, renders: [hud, finished(4)] }, { exists: false, renders: [] }]);
    expect(await both.renders.pickUpTakeFolderRenders()).toEqual({ added: 2, takeKeys: ['s/b0'], gone: 0 });
  });

  it('drops the answer when another project opened meanwhile', async () => {
    const setup = setUp([{ exists: true, renders: [finished(1)] }, { exists: true, renders: [] }]);
    setup.io.fetchStates = vi.fn(async () => { setup.swap({}); return [{ exists: true, renders: [finished(1)] }, { exists: true, renders: [] }]; });
    expect(await setup.renders.pickUpTakeFolderRenders()).toEqual({ added: 0, takeKeys: [], gone: 0 });
    expect(rendersOf(setup.index, 's/b0')).toEqual([]);
  });

  it('logs a failed check and changes nothing', async () => {
    const { renders, markDirty, io } = setUp(null);
    expect(await renders.pickUpTakeFolderRenders()).toEqual({ added: 0, takeKeys: [], gone: 0 });
    expect(markDirty).not.toHaveBeenCalled();
    expect(io.log).toHaveBeenCalledTimes(1);
  });
});
