import { describe, it, expect } from 'vitest';
import {
  canRender, clipStatus, collectClips, demoChoice, isDimmed, jobsByTake, killsWords, NO_RECORDER, passesFilters, renderState, RUN, runState,
  capturedBefore, countPageClips, isBlenderTake, isUnderTab, killsLine, MAYBE_TAB, roomTexts, sortClips, tabCounts, takeFolderOf, tickWords, videoOf, waitingText,
} from './clips_page_logic.js';
import { recordTake } from './take_index.js';
import { forgetRender, recordRender, videoToLocate } from './take_renders.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const streak = (n, more = {}) => ({
  uid: `d#${n}`, kill_count: 2, kills: [[n, n, 'Weapon::Garand'], [n + 1, n + 1, 'Weapon::Garand']], ...more,
});
const demo = (...streaks) => ({ path: 'd', name: 'd.dem', streaks });
const names = (clips) => clips.map((clip) => clip.uid);

describe('the clips of the project', () => {
  it('are the marked and captured highlights, every ticked one, and a skipped one with a take', () => {
    const takeIndex = {};
    recordTake(takeIndex, 's/take0', ['d#6'], { captured_at: 1 });
    recordTake(takeIndex, 's/take1', ['d#7'], { captured_at: 1 });
    const demos = [demo(
      streak(1), streak(2, { curation: 'Keep' }), streak(3, { selected: true }), streak(4, { status: 'Pending' }),
      streak(5, { curation: 'Skip' }), streak(6, { curation: 'Skip' }), streak(7),
    )];
    expect(names(collectClips(demos, takeIndex))).toEqual(['d#2', 'd#3', 'd#4', 'd#6', 'd#7']);
    // The skipped one is there for its take; the sidebar's number leaves it out too.
    expect(collectClips(demos, takeIndex).filter((clip) => !clip.counted).map((clip) => clip.uid)).toEqual(['d#6']);
    expect(countPageClips(demos, takeIndex)).toBe(4);
  });

  it('keep one that was changed here, whatever it is now', () => {
    const plain = streak(1);
    expect(names(collectClips([demo(plain)], {}))).toEqual([]);
    expect(names(collectClips([demo(plain)], {}, new Map([[plain, true]])))).toEqual(['d#1']);
  });

  it('a Maybe with nothing done about it waits under its own tab, out of the numbers', () => {
    const takeIndex = {};
    recordTake(takeIndex, 's/take0', ['d#2'], { captured_at: 1 });
    const maybe = { curation: 'Maybe' };
    const demos = [demo(
      streak(1, maybe), streak(2, maybe), streak(3, { ...maybe, selected: true }), streak(4, { ...maybe, status: 'Captured' }), streak(5, { curation: 'Keep' }),
    )];
    const clips = collectClips(demos, takeIndex);
    const under = (tab) => names(clips.filter((clip) => isUnderTab(clip, tab)));
    expect(under('')).toEqual(['d#2', 'd#3', 'd#4', 'd#5']);
    expect(under('Pending')).toEqual(['d#2', 'd#3', 'd#5']);
    expect(under(MAYBE_TAB)).toEqual(['d#1', 'd#2', 'd#3', 'd#4']);
    expect(countPageClips(demos, takeIndex)).toBe(4);
  });

  it('one changed here stays under the tab it was under', () => {
    const [unticked, answered] = [streak(1, { curation: 'Maybe' }), streak(2, { curation: 'Skip' })];
    const clips = collectClips([demo(unticked, answered)], {}, new Map([[unticked, true], [answered, false]]));
    const under = (tab) => names(clips.filter((clip) => isUnderTab(clip, tab)));
    expect(under('')).toEqual(['d#1']);
    expect(under(MAYBE_TAB)).toEqual(['d#1', 'd#2']);
    expect(clips.some((clip) => clip.counted)).toBe(false);
  });

  it('name their takes, the newest first', () => {
    const takeIndex = {};
    recordTake(takeIndex, 's/take0', ['d#1'], { captured_at: 5 });
    recordTake(takeIndex, 's/take1', ['d#1'], { captured_at: 9 });
    expect(collectClips([demo(streak(1))], takeIndex)[0].keys).toEqual(['s/take1', 's/take0']);
  });

  it('are Pending until a capture, and greyed when skipped or a Maybe with a take', () => {
    expect([undefined, 'None', 'Pending', 'Captured', 'Rendered'].map((status) => clipStatus({ status })))
      .toEqual(['Pending', 'Pending', 'Pending', 'Captured', 'Rendered']);
    expect(isDimmed({ streak: { curation: 'Skip' }, keys: [] })).toBe(true);
    expect(isDimmed({ streak: { curation: 'Maybe' }, keys: [] })).toBe(false);
    expect(isDimmed({ streak: { curation: 'Maybe' }, keys: ['t'] })).toBe(true);
    expect(isDimmed({ streak: { curation: 'Keep' }, keys: ['t'] })).toBe(false);
  });
});

describe('what a take is doing', () => {
  const job = (status, more = {}) => ({ id: status, take_key: 't', take_folder: 'D:/t', status, progress: 0, ...more });

  it('is the busiest of its renders', () => {
    expect(renderState(undefined)).toBe(null);
    expect(renderState([job('Finished')])).toBe(null);
    expect(renderState([job('Error'), job('Queued')], true)).toEqual({ kind: 'queued' });
    // Put there by a scan: nothing renders it until it is asked for.
    expect(renderState([job('Queued')], false)).toBe(null);
    expect(renderState([job('Finished'), job('Error')])).toEqual({ kind: 'failed' });
    expect(renderState([job('Rendering', { progress: 40 }), job('Rendering', { progress: 61 })])).toEqual({ kind: 'rendering', percent: 51 });
  });

  it('finds the newest take with a folder and the newest video', () => {
    const takeIndex = {};
    recordTake(takeIndex, 'new', ['u'], { captured_at: 2 });
    recordTake(takeIndex, 'old', ['u'], { captured_at: 1, take_folder: 'D:/old' });
    recordRender(takeIndex, 'old', { started_unix_ms: 5, stream: 'main', output_path: 'E:/old.mov' });
    const keys = ['new', 'old'];
    expect(takeFolderOf(takeIndex, keys, new Map())).toEqual({ key: 'old', folder: 'D:/old' });
    expect(videoOf(takeIndex, keys, new Map())).toMatchObject({ output_path: 'E:/old.mov', started_unix_ms: 5, stream: 'main' });
    const listed = jobsByTake([job('Finished', { take_key: 'new', take_folder: 'D:/new', output_path: 'E:/new.mov' }), { id: 'x' }]);
    expect(takeFolderOf(takeIndex, keys, listed)).toEqual({ key: 'new', folder: 'D:/new' });
    expect(videoOf(takeIndex, keys, listed)).toEqual({ output_path: 'E:/new.mov' });
    expect(takeFolderOf(takeIndex, [], listed)).toBe(null);
    expect(videoOf(takeIndex, [], listed)).toBe(null);
  });

  it("a HUD's own video is not the clip's, listed or recorded, and a forgotten video is not either", () => {
    const takeIndex = {};
    recordTake(takeIndex, 'a', ['u'], { captured_at: 1 });
    recordRender(takeIndex, 'a', { started_unix_ms: 6, stream: 'hud:hudcolor', output_path: 'E:/a_hud.mov' });
    const hud = job('Finished', { take_key: 'a', output_path: 'E:/a_hud.mov', stream: 'HUD ONLY' });
    expect(videoOf(takeIndex, ['a'], new Map())).toBe(null);
    expect(videoOf(takeIndex, ['a'], jobsByTake([hud]))).toBe(null);
    recordRender(takeIndex, 'a', { started_unix_ms: 5, stream: 'all', output_path: 'E:/a.mov' });
    recordRender(takeIndex, 'a', { started_unix_ms: 7, stream: 'all', output_path: 'E:/gone.mov' });
    forgetRender(takeIndex, 'a', { started_unix_ms: 7, stream: 'all' });
    expect(videoOf(takeIndex, ['a'], new Map())).toMatchObject({ output_path: 'E:/a.mov' });
    expect(videoOf(takeIndex, ['a'], jobsByTake([hud, job('Finished', { take_key: 'a', output_path: 'E:/a2.mov', stream: 'all' })]))).toMatchObject({ output_path: 'E:/a2.mov' });
  });

  it("a video is asked for with the render it is of, so another's of that name isn't shown for it", () => {
    const takeIndex = {};
    recordTake(takeIndex, 'a', ['u'], { captured_at: 1 });
    recordRender(takeIndex, 'a', { started_unix_ms: 5, stream: 'all', output_path: 'E:/a.mov', output_size_bytes: 9 });
    const asked = { path: 'E:/a.mov', started_unix_ms: 5, stream: 'all', size_bytes: 9, name_taken: false };
    // The list's row lost its video to a newer render of that name.
    const taken = jobsByTake([job('Finished', { take_key: 'a', output_path: '', stream: 'all' })]);
    expect(videoToLocate(videoOf(takeIndex, ['a'], taken), { bySize: true })).toEqual(asked);
    const history = [
      { started_unix_ms: 5, stream: 'all', outcome: 'finished', output_path: 'E:/a.mov', output_size_bytes: 9 },
      { started_unix_ms: 6, stream: 'all', outcome: 'failed' },
    ];
    const listed = jobsByTake([job('Finished', { take_key: 'a', output_path: 'E:/a.mov', stream: 'NORMAL', history })]);
    expect(videoToLocate(videoOf({}, ['a'], listed), { bySize: true })).toEqual(asked);
  });

  it('lets Render take only a captured clip with a take that nothing renders yet', () => {
    const take = { key: 't', folder: 'D:/t' };
    const captured = { status: 'Captured' };
    expect(canRender({ streak: captured, take, state: null })).toBe(true);
    expect(canRender({ streak: captured, take, state: { kind: 'failed' } })).toBe(true);
    expect(canRender({ streak: captured, take, state: { kind: 'queued' } })).toBe(false);
    expect(canRender({ streak: captured, take: null, state: null })).toBe(false);
    expect(canRender({ streak: { status: 'Rendered' }, take, state: null })).toBe(false);
    expect(canRender({ streak: {}, take, state: null })).toBe(false);
    expect(canRender({ streak: captured, take, state: { kind: 'starting' } })).toBe(false);
  });

  it("an AGR take can't be rendered", () => {
    const takeIndex = {};
    recordTake(takeIndex, 'agr', ['u'], { captured_at: 1, capture_mode: 'agr', take_folder: 'D:/agr' });
    recordTake(takeIndex, 'obs', ['u'], { captured_at: 1, capture_mode: 'obs', take_folder: 'D:/obs' });
    expect(isBlenderTake(takeIndex, { key: 'agr' })).toBe(true);
    expect(isBlenderTake(takeIndex, { key: 'obs' })).toBe(false);
    expect(isBlenderTake(takeIndex, null)).toBe(false);
    expect(canRender({ streak: { status: 'Captured' }, take: { key: 'agr' }, state: null, forBlender: true })).toBe(false);
  });
});

describe('what a row says of its kills', () => {
  const kills = ['Garand', 'Colt', 'Garand', ''].map((weapon, i) => [i, i, `Weapon::${weapon}`]);

  it('counts the weapons of the Kill Range', () => {
    expect(killsWords({ kills })).toEqual({ range: 'Kills 1–4 of 4', weapons: 'Garand ×2 · Colt · Unknown' });
    expect(killsWords({ kills, start_index: 1, end_index: 2 })).toEqual({ range: 'Kills 2–3 of 4', weapons: 'Colt · Garand' });
    expect(killsWords({ kills, start_index: 2, end_index: 2 }).range).toBe('Kill 3 of 4');
    expect(killsWords({ kills: kills.slice(0, 1) }).range).toBe('Kill 1 of 1');
  });

  it('names the kills in a row only for a clip that is cut', () => {
    expect(killsLine({ kills })).toBe('Garand ×2 · Colt · Unknown');
    expect(killsLine({ kills, start_index: 1, end_index: 2 })).toBe('Colt · Garand, kills 2–3 of 4');
    expect(killsLine({ kill_count: 3 })).toBe('3 kills');
  });

  it('says the count alone for a row saved with no kills', () => {
    expect(killsWords({ kill_count: 3 })).toEqual({ range: '3 kills', weapons: '' });
  });
});

describe('before a capture', () => {
  it('counts the clips it records again', () => {
    const clips = [['t1'], []].flatMap((keys) => ['Pending', 'Captured'].map((status) => ({ keys, streak: { status } })));
    expect(capturedBefore(clips)).toBe(3);
    expect(S.capturesAgain(1, 1)).toBe('The ticked clip was captured already, and is captured again as a new take.');
    expect(S.capturesAgain(2, 2)).toBe('All 2 ticked clips were captured already, and are captured again as new takes.');
    expect(S.capturesAgain(1, 3)).toBe('1 of the 3 ticked clips was captured already, and is captured again as a new take.');
  });

  it("words Capture's own readouts of the room, and leaves an error alone", () => {
    const { footerRequiredSpace } = STRINGS.CAPTURE_CONFIG;
    const { exportPoolFree, EXPORT_POOL_ERROR } = STRINGS.MAIN;
    expect(roomTexts(footerRequiredSpace('21.63'), exportPoolFree('476.8'))).toEqual(['Needs 21.63 GB', '476.8 GB free']);
    expect(roomTexts(footerRequiredSpace('21.63'), EXPORT_POOL_ERROR)[1]).toBe(EXPORT_POOL_ERROR);
  });
});

describe('the line under the list', () => {
  it('counts the clips, and names the rows that are none', () => {
    expect(S.clipsShown(7, 7, { skipped: 0, left: 0 })).toBe('7 clips');
    expect(S.clipsShown(4, 7, { skipped: 1, left: 2 })).toBe('4 shown of 7 clips · 1 skipped, but already captured · 2 you took out just now');
  });
});

describe('the list', () => {
  const clip = (name, more = {}) => ({ name, text: `${name} d.dem\ndod_flash`, demo: { path: 'd' }, recorder: NO_RECORDER, keys: [], streak: streak(1), ...more });
  const none = { search: '', recorder: '', demo: '' };

  it('is what the search, the recorder and the demo all let through', () => {
    const a = clip('flash_01', { recorder: 'p1' });
    expect(passesFilters(a, none)).toBe(true);
    expect(passesFilters(a, { ...none, search: ' FLASH  dod_ ' })).toBe(true);
    expect(passesFilters(a, { ...none, search: 'flash anzio' })).toBe(false);
    expect(passesFilters(a, { ...none, recorder: 'p1', demo: 'd' })).toBe(true);
    expect(passesFilters(a, { ...none, recorder: NO_RECORDER })).toBe(false);
    expect(passesFilters(a, { ...none, demo: 'other' })).toBe(false);
    // A half in parts is a choice of all of them.
    expect(passesFilters(a, { ...none, demo: demoChoice(['part_1', 'd']) })).toBe(true);
    expect(passesFilters(a, { ...none, demo: demoChoice(['part_1', 'part_2']) })).toBe(false);
  });

  it('counts each tab', () => {
    const clips = ['Captured', 'None', undefined, 'Rendered'].map((status) => ({ streak: { status }, counted: true }));
    const maybes = [{ streak: { curation: 'Maybe' }, counted: false }, { streak: { curation: 'Maybe', status: 'Captured' }, counted: true }];
    expect(tabCounts([...clips, { streak: { status: 'Captured' }, counted: false }])).toEqual({ '': 4, Pending: 2, Captured: 1, Rendered: 1, maybe: 0 });
    expect(tabCounts(maybes)).toEqual({ '': 1, Pending: 0, Captured: 1, Rendered: 0, maybe: 2 });
  });

  it('sorts, and leaves equal ones in the demos\' order', () => {
    const takeIndex = {};
    recordTake(takeIndex, 't1', ['a'], { captured_at: 1 });
    recordTake(takeIndex, 't2', ['b'], { captured_at: 2 });
    const clips = [
      clip('clip10', { streak: { kill_count: 3, status: 'Rendered' }, keys: ['t1'] }),
      clip('clip9', { streak: { kill_count: 5 } }),
      clip('clip1', { streak: { kill_count: 3, status: 'Captured' }, keys: ['t2'] }),
    ];
    const by = (sort) => sortClips(clips, sort, takeIndex).map((c) => c.name);
    expect(by('demos')).toEqual(['clip10', 'clip9', 'clip1']);
    expect(by('name')).toEqual(['clip1', 'clip9', 'clip10']);
    expect(by('kills')).toEqual(['clip9', 'clip10', 'clip1']);
    expect(by('take')).toEqual(['clip1', 'clip10', 'clip9']);
    expect(by('status')).toEqual(['clip9', 'clip1', 'clip10']);
  });

  it('says how many are ticked, and how many of those a filter hides', () => {
    expect(tickWords({ ticked: 0, hidden: 0 })).toBe(S.NONE_TICKED);
    expect(tickWords({ ticked: 3, hidden: 0 })).toBe('3 ticked');
    expect(tickWords({ ticked: 3, hidden: 1 })).toBe('3 ticked, 1 hidden');
  });
});

describe('the main button', () => {
  const now = { renderOnly: false, rendersAfter: true, ticked: 3, toRender: 1, captureReason: '', renderReason: '' };

  it('follows the setting for what a batch leaves, and Render counts its own', () => {
    expect(runState(now)).toEqual({ mode: RUN.CAPTURE_AND_RENDER, count: 3, reason: '' });
    expect(runState({ ...now, rendersAfter: false })).toEqual({ mode: RUN.CAPTURE, count: 3, reason: '' });
    expect(runState({ ...now, renderOnly: true })).toEqual({ mode: RUN.RENDER, count: 1, reason: '' });
  });

  it('says why it is off', () => {
    expect(runState({ ...now, captureReason: 'no room' }).reason).toBe('no room');
    expect(runState({ ...now, renderOnly: true, renderReason: 'no folder' }).reason).toBe('no folder');
    expect(runState({ ...now, renderOnly: true, toRender: 0, renderReason: 'no folder' }).reason).toBe(S.NOTHING_TO_RENDER);
    expect(runState({ ...now, renderOnly: true, toRender: 0, needsScan: true }).reason).toBe(S.NEEDS_SCAN);
  });

  it('says what becomes of the other takes that wait in the render list', () => {
    const others = { mode: RUN.RENDER, waiting: 12, running: false, whileCapturing: false };
    expect(waitingText(others)).toBe(S.waitingAsksFirst(12));
    expect(waitingText({ ...others, mode: RUN.CAPTURE_AND_RENDER })).toBe(S.waitingHoldsUp(12));
    expect(waitingText({ ...others, mode: RUN.CAPTURE_AND_RENDER, whileCapturing: true })).toBe(S.waitingRenderToo(12));
    expect(waitingText({ ...others, mode: RUN.CAPTURE })).toBe('');
    expect(waitingText({ ...others, running: true })).toBe('');
    expect(waitingText({ ...others, waiting: 0 })).toBe('');
  });
});
