import { describe, it, expect } from 'vitest';
import { recordCapture } from './take_record.js';
import { recordRender } from './take_renders.js';
import { capturesOf, folderList, describeCapture, renderEntriesOf, videosToLocate, capturedWithText } from './capture_history_logic.js';

const ME = 'd.dem#1#10#20';
const OTHER = 'd.dem#2#12#30';
const labelOfUid = (uid) => (uid === OTHER ? 'Ann at 0:12' : null);
const formatSize = (b) => `${b} B`;
const context = { labelOfUid, formatSize };

const index = {
  'old/chain_00_b0': [ME],
  'new1/chain_00_b0': [ME],
  'new2/chain_01_b1': [ME, OTHER, 'gone#1#1#1'],
  'unrelated/chain_00_b0': [OTHER],
};
recordCapture(index, 'new1/chain_00_b0', { session_id: 'new1', captured_at: 1_700_000_000_000, capture_mode: 'frame_sequence', capture_fps: 300, take_folder: 'D:/caps/new1/chain_00_b0' });
recordCapture(index, 'new2/chain_01_b1', { session_id: 'new2', captured_at: 1_700_100_000_000, capture_mode: 'obs', capture_fps: 120, take_folder: 'D:/caps/new2/chain_01_b1' });
recordCapture(index, 'unrelated/chain_00_b0', { captured_at: 1_700_200_000_000 });

describe('capturesOf', () => {
  it('lists the takes holding the highlight, newest first, undated old ones last', () => {
    expect(capturesOf(index, ME).map((c) => c.takeKey)).toEqual(['new2/chain_01_b1', 'new1/chain_00_b0', 'old/chain_00_b0']);
  });

  it('a take recorded before #439 has no capture facts', () => {
    expect(capturesOf(index, ME).at(-1)).toMatchObject({ uids: [ME], record: {} });
  });

  it("a take with no date recorded goes by its session folder's name, as one from a batch that ended while Studio was closed", () => {
    const [key, dated] = ['session_20261228_193005/chain_00_b0', 'a/chain_00_b0'];
    const caught = { [dated]: [ME], [key]: [ME] };
    recordCapture(caught, dated, { captured_at: new Date(2026, 11, 20).getTime() });
    recordCapture(caught, key, { take_folder: `D:/caps/${key}` });
    const captures = capturesOf(caught, ME);
    expect(captures.map((c) => c.takeKey)).toEqual([key, dated]);
    expect(describeCapture(captures[0], ME, undefined, context).when).toBe('2026-12-28 19:30');
  });

  it('nothing for a highlight never captured, or no index', () => {
    expect(capturesOf(index, 'x#9#9#9')).toEqual([]);
    expect(capturesOf(undefined, ME)).toEqual([]);
  });

  it('folderList keeps the order, with a blank for an unrecorded folder', () => {
    expect(folderList(capturesOf(index, ME))).toEqual(['D:/caps/new2/chain_01_b1', 'D:/caps/new1/chain_00_b0', '']);
  });
});

describe('describeCapture', () => {
  const [shared, plain, old] = capturesOf(index, ME);

  it('names the mode and rate, the take, and who it is shared with', () => {
    const line = describeCapture(shared, ME, { exists: true, renders: [] }, context);
    expect(line.settings).toBe('OBS (real time) · 120 fps');
    expect(line.takeName).toBe('chain_01_b1');
    expect(line.status).toBe('exists');
    expect(line.shared).toEqual(['Ann at 0:12', 'a highlight no longer in the queue']);
    expect(line.when).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
  });

  it('a take that is not there is marked gone and its line stays', () => {
    const line = describeCapture(plain, ME, { exists: false, renders: [] }, context);
    expect(line.status).toBe('gone');
    expect(line.shared).toEqual([]);
    expect(line.settings).toBe('Frame sequence · 300 fps');
  });

  it('an old record has no date, settings or folder, and says so rather than guessing', () => {
    const line = describeCapture(old, ME, undefined, context);
    expect(line.status).toBe('unknown');
    expect(line.when).toBe('Captured earlier (date not saved)');
    expect(line.settings).toBe('settings not saved');
    expect(line.folder).toBe(null);
  });

  it('is checking until the disk answers, unchecked when the check failed', () => {
    expect(describeCapture(plain, ME, undefined, context).status).toBe('checking');
    expect(describeCapture(plain, ME, null, context).status).toBe('unchecked');
  });

  it('lists the renders newest first, with a video only for a finished one still there', () => {
    const attempt = (started, outcome, extra = {}) => ({ started_unix_ms: started, stream: 'all', codec: 'prores', fps: 60, outcome, output_path: '', ...extra });
    const state = {
      exists: true,
      renders: [
        attempt(1_700_000_100_000, 'finished', { output_path: 'D:/out/a.mov', output_exists: true, output_size_bytes: 10 }),
        attempt(1_700_000_200_000, 'finished', { output_path: 'D:/out/b.mov', output_exists: false }),
        attempt(1_700_000_300_000, 'failed', { error: 'boom' }),
      ],
    };
    const { renders } = describeCapture(plain, ME, state, context);
    expect(renders).toHaveLength(3);
    expect(renders[0].text).toContain('Failed: boom');
    expect(renders[0].videoPath).toBe(null);
    expect(renders[1].text).toContain('b.mov');
    expect(renders[1].videoPath).toBe(null);
    expect(renders[2].videoPath).toBe('D:/out/a.mov');
  });
});

describe('the renders the project recorded (#1264)', () => {
  const recorded = (started, extra = {}) => ({ started_unix_ms: started, stream: 'all', codec: 'prores', fps: 60, outcome: 'finished', output_path: `D:/out/${started}.mov`, ...extra });
  const project = { 'del/chain_00_b0': [ME] };
  recordCapture(project, 'del/chain_00_b0', { captured_at: 1_700_000_000_000, take_folder: 'D:/caps/del/chain_00_b0' });
  recordRender(project, 'del/chain_00_b0', recorded(1_700_000_100_000));
  recordRender(project, 'del/chain_00_b0', recorded(1_700_000_200_000));
  const [capture] = capturesOf(project, ME);

  it('a deleted take still lists the videos rendered from it', () => {
    const line = describeCapture(capture, ME, { exists: false, renders: [] }, context);
    expect(line.status).toBe('gone');
    expect(line.renders).toHaveLength(2);
  });

  it('a video still there gets Show video; one moved is shown where it was found; one not found is missing', () => {
    const gone = { exists: false, renders: [] };
    const answer = ['E:/sorted/1700000100000.mov', null];
    const located = new Map([...videosToLocate([capture], [gone]).keys()].map((key, i) => [key, answer[i]]));
    const { renders } = describeCapture(capture, ME, gone, { ...context, located });
    expect(renders[0]).toMatchObject({ videoPath: null, missing: true });
    expect(renders[0].text).toContain('was moved or deleted');
    expect(renders[1]).toMatchObject({ videoPath: 'E:/sorted/1700000100000.mov', missing: false });
  });

  it("two renders with one file name are asked for and shown apart, once the take folder is gone too", () => {
    const again = { 'del/chain_00_b0': [ME] };
    recordCapture(again, 'del/chain_00_b0', { captured_at: 1_700_000_000_000, take_folder: 'D:/caps/del/chain_00_b0' });
    const path = 'D:/out/clip.mov';
    recordRender(again, 'del/chain_00_b0', recorded(1, { output_path: path, output_size_bytes: 10 }));
    recordRender(again, 'del/chain_00_b0', recorded(2, { output_path: path, output_size_bytes: 20 }));
    const captures = capturesOf(again, ME);
    const gone = { exists: false, renders: [] };
    const asked = videosToLocate(captures, [gone]);
    expect([...asked.values()]).toEqual([
      { path, started_unix_ms: 1, stream: 'all', size_bytes: 10, name_taken: false },
      { path, started_unix_ms: 2, stream: 'all', size_bytes: 20, name_taken: false },
    ]);
    const answer = [null, path];
    const located = new Map([...asked.keys()].map((key, i) => [key, answer[i]]));
    const { renders } = describeCapture(captures[0], ME, gone, { ...context, located });
    expect(renders).toMatchObject([{ videoPath: path, missing: false }, { videoPath: null, missing: true }]);
  });

  it('two captures whose renders began in the same millisecond each show their own video', () => {
    const twice = { 'one/chain_00_b0': [ME], 'two/chain_00_b0': [ME] };
    ['one', 'two'].forEach((name, i) => {
      const takeKey = `${name}/chain_00_b0`;
      recordCapture(twice, takeKey, { captured_at: 1_700_000_000_000 + i, take_folder: `D:/caps/${takeKey}` });
      recordRender(twice, takeKey, recorded(1, { output_path: `D:/out/${name}.mov` }));
    });
    const captures = capturesOf(twice, ME);
    const gone = { exists: false, renders: [] };
    const asked = videosToLocate(captures, [gone, gone]);
    const located = new Map([...asked].map(([key, video]) => [key, video.path]));
    const shown = captures.map((c) => describeCapture(c, ME, gone, { ...context, located }).renders.map((r) => r.videoPath));
    expect(captures.map((c) => c.takeKey)).toEqual(['two/chain_00_b0', 'one/chain_00_b0']);
    expect(shown).toEqual([['D:/out/two.mov'], ['D:/out/one.mov']]);
  });

  it('a video Find Moved Videos relinks while the lookup is out is still shown where it was found', () => {
    const moving = { 'del/chain_00_b0': [ME] };
    recordCapture(moving, 'del/chain_00_b0', { captured_at: 1_700_000_000_000, take_folder: 'D:/caps/del/chain_00_b0' });
    recordRender(moving, 'del/chain_00_b0', recorded(1, { output_path: 'D:/out/clip.mov' }));
    const [open] = capturesOf(moving, ME);
    const gone = { exists: false, renders: [] };
    const located = new Map([...videosToLocate([open], [gone]).keys()].map((key) => [key, 'E:/sorted/clip.mov']));
    open.recordedRenders[0].output_path = 'E:/sorted/clip.mov';
    const { renders } = describeCapture(open, ME, gone, { ...context, located });
    expect(renders).toMatchObject([{ videoPath: 'E:/sorted/clip.mov', missing: false }]);
  });

  it('before the lookup answers, a recorded video has no button and is not called missing', () => {
    const { renders } = describeCapture(capture, ME, undefined, context);
    expect(renders.every((r) => r.videoPath === null && !r.missing)).toBe(true);
  });

  it("a render both the take folder and the project hold is listed once, with the folder's outcome", () => {
    const state = { exists: true, renders: [recorded(1_700_000_100_000, { output_exists: true, output_size_bytes: 10 }), recorded(1_700_000_300_000, { outcome: 'failed', output_path: '' })] };
    const entries = renderEntriesOf(capture, state);
    expect(entries.map((e) => e.started_unix_ms)).toEqual([1_700_000_100_000, 1_700_000_200_000, 1_700_000_300_000]);
    expect([...videosToLocate([capture], [state]).values()].map((v) => v.path)).toEqual(['D:/out/1700000100000.mov', 'D:/out/1700000200000.mov']);
  });
});

describe('capturedWithText (part of #1085)', () => {
  const settings = {
    hash: 'v1-0123456789abcdef', mode: 'frame_sequence', fps: 300, width: 1920, height: 1080, fov: 90,
    install: 'Half-Life - POST-Anniversary for Movies', hook: 'bundled',
    lines: ['mirv_fov 90', 'hud_draw 0'],
    commands: [{ command: 'slowmo', offset_seconds: 1, relation: 'Before' }],
    before: 5, after: 1, kill_gaps: { mode: 'keep', over_seconds: 8, speed: 4 }, decal_flush: true, app_version: '0.2.5',
  };

  it('a take with full settings shows them on one line and every command in the tooltip', () => {
    const { text, title } = capturedWithText({ settings });
    expect(text).toBe('Captured with: 1920×1080 · FOV 90 · Half-Life - POST-Anniversary for Movies · hook bundled · 5 s before, 1 s after · 2 Initial Commands, 1 Scheduled');
    expect(title).toContain('  mirv_fov 90');
    expect(title).toContain('  1 s before the clip: slowmo');
    expect(title).toContain('Settings hash v1-0123456789abcdef · DoD Studio 0.2.5');
  });

  it('fast-forwarded gaps are named; kept ones are not', () => {
    const fast = { ...settings, kill_gaps: { mode: 'fast_forward', over_seconds: 8, speed: 4 } };
    expect(capturedWithText({ settings: fast }).text).toContain('gaps over 8 s at 4x');
    expect(capturedWithText({ settings }).text).not.toContain('gaps');
  });

  it('a take saved with a gap speed past 4x names the 4x its gaps played at', () => {
    const old = { ...settings, kill_gaps: { mode: 'fast_forward', over_seconds: 8, speed: 16 } };
    expect(capturedWithText({ settings: old }).text).toContain('gaps over 8 s at 4x');
  });

  it('a take without a record says its settings were not saved, and nothing more', () => {
    expect(capturedWithText({}).text).toBe('Captured with: settings not saved');
    expect(capturedWithText(undefined).text).toBe('Captured with: settings not saved');
  });

  it('describeCapture carries the line for every take, old ones included', () => {
    const [, , old] = capturesOf(index, ME);
    expect(describeCapture(old, ME, undefined, context).capturedWith.text).toBe('Captured with: settings not saved');
  });
});
