import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { pruneTakeIndex, markBlockCaptured, resolveTake } from './take_index.js';
import { attachCaptures, capturesToSave, recordCapture } from './take_record.js';
import {
  rendersOf, recordRender, recordTakeFolderRenders, attachRenders, rendersToSave, carryRenders,
  projectRenderedVideos, withoutTakenNames, existingVideos, relocateRender, movedFromOf, forgetRender, unforgetRender,
} from './take_renders.js';
import * as before1085Renders from './test_fixtures/take_renders_before_1085.js';
import * as before1264Index from './test_fixtures/take_index_before_1264.js';
import * as before1264Record from './test_fixtures/take_record_before_1264.js';

const oldProject = () => JSON.parse(readFileSync(new URL('./test_fixtures/project_before_439.json', import.meta.url), 'utf8'));
const FIRST = 'C:/demos/fotw.dem#3#100#400';
const SECOND = 'C:/demos/fotw.dem#4#300#700';
const KEY = 'session_b/chain_00_b0';

const finished = (started, extra = {}) => ({
  started_unix_ms: started, stream: 'all', codec: 'prores', fps: 60, outcome: 'finished',
  output_path: `D:/exports/clip_${started}.mov`, output_size_bytes: 10, ...extra,
});

/** What project_session.js writes and reads, in the parts #439 and #1264 touch. */
function saveProject(takeIndex, knownUids) {
  const pruned = pruneTakeIndex(takeIndex, knownUids);
  return JSON.stringify({ takeIndex: pruned, takeCaptures: capturesToSave(pruned), takeRenders: rendersToSave(pruned) }, null, 2);
}
function loadProject(json) {
  const data = JSON.parse(json);
  const takeIndex = data.takeIndex || {};
  attachCaptures(takeIndex, data.takeCaptures);
  attachRenders(takeIndex, data.takeRenders);
  return takeIndex;
}

/** What an older build (origin/dev before #1264) writes and reads, verbatim readers. */
function oldBuildSave(takeIndex, knownUids) {
  const pruned = before1264Index.pruneTakeIndex(takeIndex, knownUids);
  return JSON.stringify({ takeIndex: pruned, takeCaptures: before1264Record.capturesToSave(pruned) }, null, 2);
}
function oldBuildLoad(json) {
  const data = JSON.parse(json);
  const takeIndex = data.takeIndex || {};
  before1264Record.attachCaptures(takeIndex, data.takeCaptures);
  return takeIndex;
}

function capturedProject() {
  const project = oldProject();
  const takeIndex = loadProject(JSON.stringify(project));
  const streaks = project.demos[0].streaks;
  markBlockCaptured(
    { take_key: KEY, take_folder: 'D:/caps/session_b/chain_00_b0', source_streak_indices: [0, 1] },
    { sessionId: 'session_b', streaks, demoPaths: [project.demos[0].path, project.demos[0].path], captureMode: 'direct_to_video', captureFps: 240 },
    takeIndex,
  );
  return takeIndex;
}

describe('a project that never rendered', () => {
  it('saves byte for byte as a build from before #1264 saves it', () => {
    const json = JSON.stringify(oldProject());
    expect(saveProject(loadProject(json), [FIRST, SECOND])).toBe(oldBuildSave(oldBuildLoad(json), [FIRST, SECOND]));
    const captured = capturedProject();
    expect(saveProject(captured, [FIRST, SECOND])).not.toContain('takeRenders');
  });
});

describe('a project saved with renders, opened by an older build', () => {
  function renderedProjectJson() {
    const takeIndex = capturedProject();
    recordRender(takeIndex, KEY, finished(1_700_000_100_000));
    recordRender(takeIndex, KEY, finished(1_700_000_200_000, { stream: 'hudcolor', codec: 'png' }));
    return saveProject(takeIndex, [FIRST, SECOND]);
  }

  it('keeps takeIndex as bare uid lists and takeCaptures as they were', () => {
    const data = JSON.parse(renderedProjectJson());
    Object.values(data.takeIndex).forEach((entry) => expect(Array.isArray(entry)).toBe(true));
    expect(data.takeRenders[KEY]).toHaveLength(2);
    expect(data.takeCaptures[KEY]).toMatchObject({ capture_fps: 240, take_folder: 'D:/caps/session_b/chain_00_b0' });
  });

  it("works with origin/dev's readers: resolve, captures, rename, prune, record", () => {
    const takeIndex = oldBuildLoad(renderedProjectJson());
    expect(before1264Index.resolveTake(takeIndex, KEY)).toEqual([FIRST, SECOND]);
    expect(before1264Record.captureOf(takeIndex, KEY)).toMatchObject({ capture_mode: 'direct_to_video', capture_fps: 240 });
    before1264Index.renameDemoInTakeIndex(takeIndex, 'C:/demos/fotw.dem', 'D:/new/fotw.dem');
    const pruned = before1264Index.pruneTakeIndex(takeIndex, ['D:/new/fotw.dem#3#100#400']);
    expect(pruned[KEY]).toEqual(['D:/new/fotw.dem#3#100#400']);
    expect(before1264Record.captureOf(pruned, KEY).capture_fps).toBe(240);
  });

  it('the older build saves it without takeRenders and otherwise unchanged (the accepted loss)', () => {
    const json = renderedProjectJson();
    const resaved = JSON.parse(oldBuildSave(oldBuildLoad(json), [FIRST, SECOND]));
    const original = JSON.parse(json);
    expect('takeRenders' in resaved).toBe(false);
    expect(resaved.takeIndex).toEqual(original.takeIndex);
    expect(resaved.takeCaptures).toEqual(original.takeCaptures);
  });

  it('this build reads that back with no renders, and the take folders fill them again', () => {
    const json = oldBuildSave(oldBuildLoad(renderedProjectJson()), [FIRST, SECOND]);
    const takeIndex = loadProject(json);
    expect(rendersOf(takeIndex, KEY)).toEqual([]);
    expect(recordTakeFolderRenders(takeIndex, KEY, [finished(1_700_000_100_000, { output_exists: true })])).toBe(1);
  });

  it('survives a save and load in this build', () => {
    const takeIndex = loadProject(renderedProjectJson());
    expect(rendersOf(takeIndex, KEY).map((r) => r.stream)).toEqual(['all', 'hudcolor']);
    expect(resolveTake(takeIndex, KEY)).toEqual([FIRST, SECOND]);
  });
});

describe('recordRender', () => {
  it('keeps the settings, path and time, not the outcome or disk state', () => {
    const index = { k: ['u'] };
    expect(recordRender(index, 'k', finished(5, { output_exists: true, error: null }))).toBe(true);
    expect(rendersOf(index, 'k')).toEqual([{ started_unix_ms: 5, stream: 'all', codec: 'prores', fps: 60, output_path: 'D:/exports/clip_5.mov', output_size_bytes: 10 }]);
  });

  it('records each render once, both halves of a HUD pair, oldest first', () => {
    const index = { k: ['u'] };
    recordRender(index, 'k', finished(9));
    expect(recordRender(index, 'k', finished(9))).toBe(false);
    recordRender(index, 'k', finished(9, { stream: 'hudcolor' }));
    recordRender(index, 'k', finished(3));
    expect(rendersOf(index, 'k').map((r) => [r.started_unix_ms, r.stream])).toEqual([[3, 'all'], [9, 'all'], [9, 'hudcolor']]);
  });

  it('ignores a take the project does not know, and unfinished or pathless attempts', () => {
    const index = { k: ['u'] };
    expect(recordRender(index, 'other', finished(1))).toBe(false);
    expect(recordRender(index, 'k', finished(1, { outcome: 'failed' }))).toBe(false);
    expect(recordRender(index, 'k', finished(1, { output_path: '' }))).toBe(false);
    expect(recordRender(index, 'k', null)).toBe(false);
    expect(rendersToSave(index)).toBeUndefined();
  });

  it('is never part of the index when it is serialised or listed', () => {
    const index = { k: ['u'] };
    recordRender(index, 'k', finished(1));
    expect(JSON.stringify(index)).toBe('{"k":["u"]}');
    expect(Object.keys(index)).toEqual(['k']);
  });
});

describe('pruning and loading', () => {
  it('pruning carries the renders of the takes it keeps and drops the rest', () => {
    const index = { keep: ['u'], drop: ['gone'] };
    recordRender(index, 'keep', finished(1));
    recordRender(index, 'drop', finished(2));
    expect(Object.keys(rendersToSave(pruneTakeIndex(index, ['u'])))).toEqual(['keep']);
    const to = {};
    carryRenders(index, to);
    expect(rendersToSave(to)).toBeUndefined();
  });

  it('a bad takeRenders in a project file is ignored', () => {
    const index = { k: ['u'] };
    attachRenders(index, 'nope');
    attachRenders(index, [1]);
    attachRenders(index, { k: 'nope' });
    attachRenders(index, { k: [{ started_unix_ms: 1 }] });
    expect(rendersToSave(index)).toBeUndefined();
  });
});

describe('projectRenderedVideos (the whole-project export list)', () => {
  it('lists takes in capture order, undated last, each take oldest render first', () => {
    const index = { late: ['a'], early: ['b'], undated: ['c'], unrendered: ['d'] };
    recordCapture(index, 'late', { captured_at: 200 });
    recordCapture(index, 'early', { captured_at: 100 });
    recordRender(index, 'late', finished(7));
    recordRender(index, 'early', finished(9));
    recordRender(index, 'early', finished(8, { stream: 'hudcolor' }));
    recordRender(index, 'undated', finished(1));
    expect(projectRenderedVideos(index).map((v) => [v.takeKey, v.started_unix_ms])).toEqual([
      ['early', 8], ['early', 9], ['late', 7], ['undated', 1],
    ]);
    expect(projectRenderedVideos(index)[0].uids).toEqual(['b']);
  });

  it('orders an undated take by the time in its folder name, among the dated ones', () => {
    const at = (...parts) => new Date(parts[0], parts[1] - 1, ...parts.slice(2)).getTime();
    const index = { evening: ['a'], morning: ['b'], none: ['c'], 'session_20261107_050000/chain_00_b0': ['d'] };
    recordCapture(index, 'evening', { captured_at: at(2026, 11, 7, 17, 39, 0) });
    recordCapture(index, 'morning', { take_folder: 'D:/caps/session_20261107_043108/chain_00_b0' });
    recordRender(index, 'evening', finished(1));
    recordRender(index, 'morning', finished(2));
    recordRender(index, 'none', finished(3));
    recordRender(index, 'session_20261107_050000/chain_00_b0', finished(4));
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([2, 4, 1, 3]);
  });

  it('keeps a take with neither a time nor a dated folder where it was, after the dated', () => {
    const index = { b: ['a'], a: ['b'], dated: ['c'] };
    recordCapture(index, 'b', { take_folder: 'D:/caps/misc/chain_00' });
    recordCapture(index, 'dated', { captured_at: 5 });
    recordRender(index, 'b', finished(1));
    recordRender(index, 'a', finished(2));
    recordRender(index, 'dated', finished(3));
    expect(projectRenderedVideos(index).map((v) => v.takeKey)).toEqual(['dated', 'a', 'b']);
  });

  it('withoutTakenNames leaves a file name two renders share to the newest one', () => {
    const video = (takeKey, started, output_path, stream = 'all') => ({ takeKey, started_unix_ms: started, stream, output_path });
    const other = video('old', 5, 'D:/v/other.mov');
    const newest = video('new', 30, 'd:\\v\\CLIP.mov');
    // `old` was rendered at 1 and again at 2 to a name its video had left, and
    // then `new` got that name: a file with no tag there is `new`'s.
    expect(withoutTakenNames([
      video('old', 1, 'D:/v/clip.mov'), video('old', 2, 'D:/v/clip.mov'), other, newest,
    ])).toEqual([
      { ...video('old', 2, 'D:/v/clip.mov'), name_taken: true }, other, newest,
    ]);
    // The one take rendered again: its older video was replaced, not lost.
    expect(withoutTakenNames([
      video('a', 1, 'D:/v/clip.mov'), video('a', 2, 'D:/v/clip.mov'),
    ])).toEqual([video('a', 2, 'D:/v/clip.mov')]);
  });

  it('existingVideos keeps the found ones at their current paths', () => {
    const videos = [{ output_path: 'a' }, { output_path: 'b' }, { output_path: 'c' }];
    expect(existingVideos(videos, ['a', null, 'E:/moved/c'])).toEqual([{ output_path: 'a' }, { output_path: 'E:/moved/c' }]);
    expect(existingVideos(videos, null)).toEqual([]);
  });

  it('nothing for an index with no renders', () => {
    expect(projectRenderedVideos({ k: ['u'] })).toEqual([]);
    expect(projectRenderedVideos(undefined)).toEqual([]);
  });
});

describe('relocateRender (#1442)', () => {
  it('points a recorded render at where a scan found it, from a copy of the entry', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    const [copy] = projectRenderedVideos(index);
    expect(relocateRender(index, KEY, copy, { output_path: 'E:/sorted/best.mov', output_size_bytes: null, content_hash: 'abc' })).toBe(true);
    expect(rendersOf(index, KEY)[0]).toMatchObject({ output_path: 'E:/sorted/best.mov', output_size_bytes: 10, content_hash: 'abc' });
    expect(relocateRender(index, KEY, copy, { output_path: 'E:/sorted/best.mov', content_hash: 'abc' })).toBe(false);
  });

  it('changes nothing for a render the project does not have', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    expect(relocateRender(index, KEY, finished(2), { output_path: 'E:/x.mov' })).toBe(false);
    expect(relocateRender(index, 'other/key', finished(1), { output_path: 'E:/x.mov' })).toBe(false);
  });

  it('keeps each path a render moved away from, once, oldest first (#1514)', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    const [copy] = projectRenderedVideos(index);
    relocateRender(index, KEY, copy, { output_path: 'E:/sorted/a.mov' });
    relocateRender(index, KEY, copy, { output_path: 'H:/movie/a.mov' });
    // Found again where it already is, then a case-only spelling of it.
    relocateRender(index, KEY, copy, { output_path: 'H:/movie/a.mov' });
    relocateRender(index, KEY, copy, { output_path: 'H:/Movie/A.mov' });
    expect(movedFromOf(rendersOf(index, KEY)[0])).toEqual(['D:/exports/clip_1.mov', 'E:/sorted/a.mov']);
  });

  it('drops a moved-from path the video was moved back to', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    const [copy] = projectRenderedVideos(index);
    relocateRender(index, KEY, copy, { output_path: 'E:/sorted/a.mov' });
    relocateRender(index, KEY, copy, { output_path: 'D:\\exports\\clip_1.mov' });
    expect(movedFromOf(rendersOf(index, KEY)[0])).toEqual(['E:/sorted/a.mov']);
  });

  it('a fingerprint taken in place adds no moved-from path', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    const [copy] = projectRenderedVideos(index);
    relocateRender(index, KEY, copy, { output_path: 'D:/exports/clip_1.mov', content_hash: 'ab' });
    expect('moved_from' in rendersOf(index, KEY)[0]).toBe(false);
  });

  it('moved_from survives a save and load here and in a build from before it', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    relocateRender(index, KEY, projectRenderedVideos(index)[0], { output_path: 'E:/sorted/a.mov' });
    const json = saveProject(index, new Set([FIRST]));
    expect(movedFromOf(rendersOf(loadProject(json), KEY)[0])).toEqual(['D:/exports/clip_1.mov']);
    // A build from before #1514 keeps a render's entry whole: it reads the
    // path it knows and saves the field it doesn't back unchanged.
    const old = { [KEY]: [FIRST] };
    before1085Renders.attachRenders(old, JSON.parse(json).takeRenders);
    expect(before1085Renders.rendersOf(old, KEY)[0].output_path).toBe('E:/sorted/a.mov');
    expect(before1085Renders.rendersToSave(old)[KEY][0].moved_from).toEqual(['D:/exports/clip_1.mov']);
  });

  it('keeps where a video that ends before its take stops, once the take is gone', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1, { stops_short: { frames: 70, of: 120 } }));
    expect(rendersOf(loadProject(saveProject(index, new Set([FIRST]))), KEY)[0].stops_short).toEqual({ frames: 70, of: 120 });
  });

  it('keeps a fingerprint the render recorded through a save and load', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1, { content_hash: 'f00d' }));
    expect(rendersOf(loadProject(saveProject(index, new Set([FIRST]))), KEY)[0].content_hash).toBe('f00d');
  });
});

describe('forgetRender (#1866)', () => {
  const project = () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    recordRender(index, KEY, finished(2));
    return index;
  };

  it('leaves a forgotten video out of the project\'s list, from a copy of the entry', () => {
    const index = project();
    const [first] = projectRenderedVideos(index);
    expect(forgetRender(index, KEY, first)).toBe(true);
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([2]);
    expect(forgetRender(index, KEY, first)).toBe(false);
  });

  it('changes nothing for a render the project does not have', () => {
    const index = project();
    expect(forgetRender(index, KEY, finished(9))).toBe(false);
    expect(forgetRender(index, 'other', finished(1))).toBe(false);
    expect(projectRenderedVideos(index)).toHaveLength(2);
  });

  it('the take folder\'s history does not add a forgotten video back', () => {
    const index = project();
    forgetRender(index, KEY, finished(1));
    expect(recordTakeFolderRenders(index, KEY, [finished(1), finished(2)])).toBe(0);
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([2]);
  });

  it('stays forgotten through a save and load', () => {
    const index = project();
    forgetRender(index, KEY, finished(1));
    const saved = JSON.parse(JSON.stringify(rendersToSave(index)));
    const reopened = { [KEY]: [FIRST] };
    attachRenders(reopened, saved);
    expect(rendersOf(reopened, KEY)).toHaveLength(2);
    expect(projectRenderedVideos(reopened).map((v) => v.started_unix_ms)).toEqual([2]);
  });

  it('stays forgotten through a save in a build from before it', () => {
    const index = project();
    forgetRender(index, KEY, finished(1));
    const json = saveProject(index, new Set([FIRST]));
    // A build from before #1866 keeps a render's entry whole: it lists the
    // video again, and saves the field it doesn't know back unchanged.
    const old = { [KEY]: [FIRST] };
    before1085Renders.attachRenders(old, JSON.parse(json).takeRenders);
    const savedThere = JSON.parse(JSON.stringify(before1085Renders.rendersToSave(old)));
    expect(savedThere[KEY][0].forgotten).toBe(true);
    const reopened = { [KEY]: [FIRST] };
    attachRenders(reopened, savedThere);
    expect(projectRenderedVideos(reopened).map((v) => v.started_unix_ms)).toEqual([2]);
  });
});

describe('unforgetRender (#1866)', () => {
  it('lists a forgotten video again, from a copy of the entry, and only once', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    recordRender(index, KEY, finished(2));
    const [first] = projectRenderedVideos(index);
    forgetRender(index, KEY, first);
    expect(unforgetRender(index, KEY, first)).toBe(true);
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([1, 2]);
    expect('forgotten' in rendersOf(index, KEY)[0]).toBe(false);
    expect(unforgetRender(index, KEY, first)).toBe(false);
  });

  it('changes nothing for a video that was never forgotten, or a render the project does not have', () => {
    const index = { [KEY]: [FIRST] };
    recordRender(index, KEY, finished(1));
    expect(unforgetRender(index, KEY, finished(1))).toBe(false);
    expect(unforgetRender(index, KEY, finished(9))).toBe(false);
    expect(unforgetRender(index, 'other', finished(1))).toBe(false);
  });
});
