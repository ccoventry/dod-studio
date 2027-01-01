import { describe, it, expect, vi } from 'vitest';
import { clipView } from './clip_view.js';
import { isRendered } from './clip_takes.js';
import { clipsOfJobs, collectClips, jobsByTake, sortClips } from './clips_page_logic.js';
import { createGoneTakes } from './gone_takes.js';
import { createProjectRenders } from './project_renders.js';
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
  const goneTakes = createGoneTakes({ getTakeIndex: () => takeIndex, markDirty, io });
  goneTakes.start();
  const say = (name, payload) => heard[name]({ payload });
  const clipOf = () => collectClips([{ path: 'd', name: 'd.dem', streaks: [streak] }], takeIndex)[0];
  const view = (jobs = []) => clipView(clipOf(), {
    takeIndex, byTake: jobsByTake(jobs), warningOf: () => null, running: false, isStarting: () => false,
  });
  /** Opens the project over what the disk says of its takes. */
  const open = (states) => createProjectRenders({
    getTakeIndex: () => takeIndex, markDirty, noteGone: goneTakes.noteFoundGone,
    io: { listen: io.listen, fetchStates: async () => states, log, now: () => 0 },
  }).pickUpTakeFolderRenders();
  return { takeIndex, markDirty, log, say, clipOf, view, open };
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

  describe('once it was rendered', () => {
    const PARTIAL = { why: 'salvaged' };
    /** `s/b2` rendered and deleted, with the row of `s/b1` as `older` has it. */
    function rendered(older, { keys } = {}) {
      const clip = setUp({ status: 'Rendered', ...(keys && { keys }) });
      recordRender(clip.takeIndex, 's/b2', video(9));
      clip.say('takes_deleted', [deleted('s/b2', { rendered: true })]);
      return { ...clip, now: clip.view(older) };
    }

    it('its row says nothing of an older take whose render failed', () => {
      const { now } = rendered([job('s/b1', 'Error', { partial: PARTIAL })]);
      expect([now.failed, now.problems, now.action.label]).toEqual([false, [], S.SHOW_VIDEO]);
      expect(now.line.text).toContain('b2');
      expect(now.take.key).toBe('s/b1');
    });

    it('its row names it, not the older take that was never rendered', () => {
      const { now } = rendered([job('s/b1')]);
      expect([now.failed, now.action.label]).toEqual([false, S.SHOW_VIDEO]);
      expect(now.line.text).toContain('b2');
    });

    it('its row is the same with no take left', () => {
      const { now } = rendered([], { keys: ['s/b2'] });
      expect([now.failed, now.take, now.action.label]).toEqual([false, null, S.SHOW_VIDEO]);
      expect(now.line.text).toContain('b2');
    });

    it('a render of the older take still shows while it runs, to cancel', () => {
      const { now } = rendered([job('s/b1', 'Rendering', { progress: 40 })]);
      expect([now.busy, now.line.text, now.action.id]).toEqual([true, S.rendering(40), 'cancel']);
    });

    it('sorts by it, as the row says', () => {
      const { clipOf, takeIndex } = rendered([job('s/b1')]);
      recordTake(takeIndex, 's/b3', ['d#3'], { captured_at: 1.5 });
      const other = { uid: 'd#3', keys: ['s/b3'], streak: { status: 'Captured' } };
      expect(sortClips([other, clipOf()], 'take', { takeIndex, byTake: new Map() }).map(({ uid }) => uid)).toEqual(['d#1', 'd#3']);
    });

    it('is still one of the clips its render batch left', () => {
      const { clipOf } = rendered([job('s/b1')]);
      const clips = [clipOf()];
      expect(clipsOfJobs([job('s/b2', 'Finished')], clips)).toEqual(clips);
      expect(clipsOfJobs([job('s/b3', 'Finished')], clips)).toEqual([]);
    });
  });

  it('deleted unrendered leaves the row to the older one: its failure, its marks and its name', () => {
    const { say, view } = setUp();
    say('takes_deleted', [deleted('s/b2')]);
    const now = view([job('s/b1', 'Error', { partial: { why: 'salvaged' } })]);
    expect([now.failed, now.action.label, now.line.text, now.problems.length]).toEqual([true, S.RENDER_AGAIN, S.RENDER_FAILED, 1]);
    expect(view([job('s/b1')]).line.text).toContain('b1');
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

describe('a take Studio deleted before, or with its project closed', () => {
  const there = { exists: true, deleted: false, renders: [] };
  const gone = { exists: false, deleted: true, renders: [] };
  const outOfReach = { exists: false, deleted: false, renders: [] };

  it('is noted as the project opens, so the clip falls back to the older one', async () => {
    const { open, view, markDirty, log } = setUp();
    expect(await open([there, gone])).toEqual({ added: 0, takeKeys: [], gone: 1 });
    expect(view().take.key).toBe('s/b1');
    expect(markDirty).toHaveBeenCalledTimes(1);
    expect(log.mock.calls.flat()).toContain('[project] noted 1 take as deleted');
    expect(await open([there, gone])).toEqual({ added: 0, takeKeys: [], gone: 0 });
    expect(markDirty).toHaveBeenCalledTimes(1);
  });

  it('marks the project once with its video too', async () => {
    const { open, markDirty } = setUp();
    const render = { ...video(9), outcome: 'finished' };
    expect(await open([there, { ...gone, renders: [render] }])).toEqual({ added: 1, takeKeys: ['s/b2'], gone: 1 });
    expect(markDirty).toHaveBeenCalledTimes(1);
  });

  it('is not one on a drive that is unplugged, or with a copy in the render list', async () => {
    const away = setUp();
    expect((await away.open([there, outOfReach])).gone).toBe(0);
    expect(away.markDirty).not.toHaveBeenCalled();
    const copied = setUp();
    copied.say('render_jobs_snapshot', [job('s/b2', 'Queued', { take_folder: 'F:/copy/s/b2' })]);
    expect((await copied.open([there, gone])).gone).toBe(0);
  });
});
