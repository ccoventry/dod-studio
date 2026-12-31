import { describe, it, expect } from 'vitest';
import { areAllForBlender, deleteNotes, isRendered, stayingNotes, takesToDelete } from './clip_takes.js';
import { jobsByTake } from './clips_page_logic.js';
import { finishedTakeFolders } from './render_selection.js';
import { recordTake } from './take_index.js';
import { recordRender, rendersOf } from './take_renders.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const FINISHED = [{ outcome: 'finished', output_exists: true, started_unix_ms: 5 }];
const job = (key, status, more = {}) => ({ id: key, take_key: key, take_folder: `D:/${key}`, status, history: [], ...more });
const clip = (uid, keys, status = 'Captured') => ({ uid, name: `clip_${uid}`, keys, streak: { status } });

describe('the takes a delete can move', () => {
  it('are those the render list holds, once each', () => {
    const jobs = [job('a', 'Finished'), job('a', 'Finished'), job('b', 'Queued'), job('other', 'Queued')];
    const clips = [clip(1, ['a', 'not-listed']), clip(2, ['a', 'b'])];
    expect(takesToDelete(clips, { byTake: jobsByTake(jobs), jobs })).toEqual({ folders: ['D:/a', 'D:/b'], rendering: false });
  });

  it('a take that renders is left out', () => {
    const jobs = [job('a', 'Rendering'), job('b', 'Finished')];
    expect(takesToDelete([clip(1, ['a']), clip(2, ['b'])], { byTake: jobsByTake(jobs), jobs })).toEqual({ folders: ['D:/b'], rendering: true });
  });
});

describe('the takes a delete leaves', () => {
  const takeIndex = {};
  recordTake(takeIndex, 'agr', [1], { captured_at: 1, capture_mode: 'agr' });
  const said = (keys, jobs) => {
    const byTake = jobsByTake(jobs);
    return stayingNotes(keys, takesToDelete([clip(1, keys)], { byTake, jobs }).folders, { byTake, takeIndex });
  };

  it('are named with why, and none when all go', () => {
    const jobs = [job('a', 'Finished'), job('b', 'Rendering')];
    expect(said(['a', 'c'], [job('a', 'Finished'), job('c', 'Queued')])).toEqual([]);
    expect(said(['a', 'c'], jobs)).toEqual(["1 more take on the disk stays, as it isn't in the render list. Scan for Takes, under ⋯ at the top, may find it."]);
    expect(said(['a', 'b', 'c', 'd'], jobs)).toEqual(['1 more take stays, as it is rendering.', S.unlistedStay(2)]);
  });

  it('a scan is not offered for one made for Blender, which it never lists', () => {
    expect(said(['a', 'agr'], [job('a', 'Finished')])).toEqual(["1 more take stays, as it was made for Blender, which Studio doesn't delete."]);
    expect(areAllForBlender(['agr'], takeIndex)).toBe(true);
    expect(areAllForBlender(['agr', 'a'], takeIndex)).toBe(false);
  });
});

describe("a delete's question", () => {
  const takeIndex = {};
  recordTake(takeIndex, 'a', [1, 2], { captured_at: 1 });
  recordTake(takeIndex, 'b', [3], { captured_at: 1 });
  const all = [clip(1, ['a']), clip(2, ['a']), clip(3, ['b'])];

  it('a take shared with a clip that is not ticked names it', () => {
    const jobs = [job('a', 'Finished', { history: FINISHED })];
    expect(deleteNotes([all[0]], ['D:/a'], { jobs, takeIndex, all })).toEqual(['Another clip loses its take too: clip_2.']);
    expect(deleteNotes([all[0], all[1]], ['D:/a'], { jobs, takeIndex, all })).toEqual([]);
  });

  it('says how many takes have no finished video', () => {
    const jobs = [job('a', 'Finished', { history: FINISHED }), job('b', 'Queued')];
    expect(deleteNotes(all, ['D:/a', 'D:/b'], { jobs, takeIndex, all })).toEqual([S.takesWithoutVideo(1, 2)]);
    expect(deleteNotes([all[2]], ['D:/b'], { jobs, takeIndex, all })).toEqual(['This take has no finished video.']);
  });

  it('counts the clips it does not name', () => {
    expect(S.alsoLoseTheirTake(['a', 'b', 'c'], 5)).toBe('5 other clips lose their take too: a, b, c, 2 more.');
    expect(S.alsoLoseTheirTake([], 1)).toBe('Another clip loses its take too.');
  });
});

describe('a clip that counts as rendered', () => {
  const nowOf = (jobs, takeIndex = {}) => ({ byTake: jobsByTake(jobs), takeIndex, finished: new Set(finishedTakeFolders(jobs)) });

  it("one captured again since its render isn't", () => {
    const now = nowOf([job('new', 'Queued'), job('old', 'Finished', { history: FINISHED })]);
    expect(isRendered(clip(1, ['new', 'old'], 'Rendered'), now)).toBe(false);
    expect(isRendered(clip(1, ['old'], 'Rendered'), now)).toBe(true);
    expect(isRendered(clip(1, ['old'], 'Captured'), now)).toBe(false);
  });

  it("goes by the project's own renders while the take isn't listed", () => {
    const takeIndex = {};
    recordTake(takeIndex, 'a', [1], { captured_at: 1 });
    expect(isRendered(clip(1, ['a'], 'Rendered'), nowOf([], takeIndex))).toBe(false);
    recordRender(takeIndex, 'a', { started_unix_ms: 4, stream: 'hud:hudcolor', output_path: 'E:/a_hud.mov' });
    expect(isRendered(clip(1, ['a'], 'Rendered'), nowOf([], takeIndex))).toBe(false);
    recordRender(takeIndex, 'a', { started_unix_ms: 5, stream: 'main', output_path: 'E:/a.mov' });
    expect(isRendered(clip(1, ['a'], 'Rendered'), nowOf([], takeIndex))).toBe(true);
    expect(isRendered(clip(1, [], 'Rendered'), nowOf([]))).toBe(true);
  });

  it("a forgotten video doesn't count", () => {
    const takeIndex = {};
    recordTake(takeIndex, 'a', [1], { captured_at: 1 });
    recordRender(takeIndex, 'a', { started_unix_ms: 5, stream: 'main', output_path: 'E:/a.mov' });
    rendersOf(takeIndex, 'a')[0].forgotten = true;
    expect(isRendered(clip(1, ['a'], 'Rendered'), nowOf([], takeIndex))).toBe(false);
  });
});
