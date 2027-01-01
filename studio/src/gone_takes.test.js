import { describe, it, expect, vi } from 'vitest';
import { clipView } from './clip_view.js';
import { isRendered } from './clip_takes.js';
import { collectClips, jobsByTake } from './clips_page_logic.js';
import { createGoneTakes } from './gone_takes.js';
import { finishedTakeFolders } from './render_selection.js';
import { attachCaptures, capturesToSave } from './take_record.js';
import { recordTake } from './take_index.js';
import { recordRender } from './take_renders.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const folderOf = (key) => `D:/caps/${key}`;
const job = (key, status = 'Queued', more = {}) => ({ id: key, take_key: key, take_folder: folderOf(key), status, history: [], ...more });
const deleted = (key, more = {}) => ({ take_folder: `${folderOf(key)}/take0000`, block_folder: folderOf(key), take_key: key, rendered: false, ...more });
const video = (n) => ({ started_unix_ms: n, stream: 'all', output_path: `E:/clip_${n}.mov` });

/** One clip of the takes `s/b1` (the older) and `s/b2`, and what the backend says. */
function setUp({ status = 'Captured', keys = ['s/b1', 's/b2'] } = {}) {
  const takeIndex = {};
  keys.forEach((key, i) => recordTake(takeIndex, key, ['d#1'], { captured_at: i + 1, take_folder: folderOf(key) }));
  const streak = { uid: 'd#1', kill_count: 2, kills: [], status };
  const markDirty = vi.fn();
  const heard = {};
  const log = vi.fn();
  const io = { listen: (name, fn) => { heard[name] = fn; return Promise.resolve(() => {}); }, log };
  createGoneTakes({ getTakeIndex: () => takeIndex, markDirty, io }).start();
  const say = (name, payload) => heard[name]({ payload });
  const clipOf = () => collectClips([{ path: 'd', name: 'd.dem', streaks: [streak] }], takeIndex)[0];
  const view = (jobs = []) => clipView(clipOf(), {
    takeIndex, byTake: jobsByTake(jobs), warningOf: () => null, running: false, isStarting: () => false,
  });
  return { takeIndex, markDirty, log, say, clipOf, view };
}

describe("a clip whose newest take Studio deleted", () => {
  it('falls back to the older one: its Render, its folder and its rows', () => {
    const { say, view, clipOf, markDirty } = setUp();
    expect(view([job('s/b1'), job('s/b2')]).take.key).toBe('s/b2');
    say('render_jobs_snapshot', [job('s/b1')]);
    say('takes_deleted', [deleted('s/b2')]);
    const now = view([job('s/b1')]);
    expect(now.take).toEqual({ key: 's/b1', folder: folderOf('s/b1') });
    expect([now.renderable, now.action.label]).toEqual([true, S.RENDER]);
    // What the row's menu finds the render list's rows by (clips_source.js).
    expect(clipOf().keys[0]).toBe('s/b1');
    expect(markDirty).toHaveBeenCalledTimes(1);
  });

  it('with no other take offers no Render', () => {
    const { say, view } = setUp({ keys: ['s/b1'] });
    say('takes_deleted', [deleted('s/b1')]);
    const now = view();
    expect([now.take, now.renderable, now.action, now.needsScan, now.renderReason]).toEqual([null, false, null, false, S.TAKE_DELETED]);
  });

  it('counts again once a scan finds it, put back from the Recycle Bin', () => {
    const { say, view, markDirty } = setUp();
    say('takes_deleted', [deleted('s/b2')]);
    say('render_jobs_snapshot', [job('s/b1'), job('s/b2')]);
    expect(view([job('s/b1'), job('s/b2')]).take.key).toBe('s/b2');
    expect(view([job('s/b1')]).take.key).toBe('s/b2');
    expect(markDirty).toHaveBeenCalledTimes(2);
  });

  it('is logged, as its return is, and nothing else is', () => {
    const { say, log } = setUp();
    say('takes_deleted', [deleted('s/b1'), deleted('s/b2'), deleted('another/b1')]);
    say('takes_deleted', [deleted('s/b2')]);
    say('render_jobs_snapshot', [job('s/b2')]);
    say('render_jobs_snapshot', [job('s/b2')]);
    expect(log.mock.calls.map(([line]) => line)).toEqual([
      '[project] noted 2 takes as deleted', '[project] noted 1 take as there again',
    ]);
  });

  it('a take captured since the last scan is not one: it stays the newest', () => {
    const { say, view } = setUp();
    say('render_jobs_snapshot', [job('s/b1')]);
    expect(view([job('s/b1')]).take).toEqual({ key: 's/b2', folder: folderOf('s/b2') });
  });

  it('a block that keeps another take, or whose copy on another drive is listed, still has one', () => {
    const { say, view, markDirty } = setUp();
    say('takes_deleted', [deleted('s/b2', { block_folder: undefined })]);
    say('render_jobs_snapshot', [job('s/b2', 'Queued', { take_folder: 'F:/copy/s/b2' })]);
    say('takes_deleted', [deleted('s/b2'), deleted('another/b1')]);
    expect(view().take.key).toBe('s/b2');
    expect(markDirty).not.toHaveBeenCalled();
  });

  it('keeps its video, and counts as rendered, when it was rendered first', () => {
    const { takeIndex, say, view, clipOf } = setUp({ status: 'Rendered' });
    recordRender(takeIndex, 's/b1', video(5));
    recordRender(takeIndex, 's/b2', video(9));
    say('takes_deleted', [deleted('s/b2', { rendered: true })]);
    expect(view([job('s/b1')]).video.output_path).toBe('E:/clip_9.mov');
    expect(view([job('s/b1')]).action.id).toBe('video');
    const now = { byTake: jobsByTake([job('s/b1')]), takeIndex, finished: new Set(finishedTakeFolders([job('s/b1')])) };
    expect(isRendered(clipOf(), now)).toBe(true);
  });

  it('is still known as one after the project is saved and opened', () => {
    const { takeIndex, say } = setUp();
    say('takes_deleted', [deleted('s/b2')]);
    const opened = { 's/b1': ['d#1'], 's/b2': ['d#1'] };
    attachCaptures(opened, JSON.parse(JSON.stringify(capturesToSave(takeIndex))));
    const [clip] = collectClips([{ path: 'd', streaks: [{ uid: 'd#1', kills: [], status: 'Captured' }] }], opened);
    expect(clip.keys).toEqual(['s/b1', 's/b2']);
  });
});
