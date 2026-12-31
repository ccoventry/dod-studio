import { describe, it, expect } from 'vitest';
import { capturesOf, describeCapture } from './capture_history_logic.js';
import { recordCapture } from './take_record.js';
import { foldedWords, foldTakes, renderRow, takeRow, takeWork } from './clip_takes_rows.js';

const ME = 'd.dem#1#10#20';
const OTHER = 'd.dem#2#12#30';
const NOW = new Date(2026, 11, 30);
const at = (month, day, hour, minute) => new Date(2026, month - 1, day, hour, minute).getTime();
const codecName = (codec) => (codec === 'prores' ? 'ProRes 422 HQ' : codec);
const context = { labelOfUid: () => 'Ann at 0:12', formatSize: (bytes) => `${bytes} B` };

/** One take of the clip as the list gets it, with the disk's answer `state`. */
function lineOf(record, state, uids = [ME]) {
  const index = { 's1/take0003': uids };
  if (record) recordCapture(index, 's1/take0003', record);
  return describeCapture(capturesOf(index, ME)[0], ME, state, context);
}
const TAKE = { captured_at: at(12, 18, 18, 0), capture_mode: 'obs', capture_fps: 120, take_folder: 'D:/caps/s1/take0003' };
const video = (more = {}) => ({ started_unix_ms: at(12, 20, 10, 15), stream: 'all', codec: 'prores', fps: 60, outcome: 'finished', output_path: 'E:/out/a_v2.mov', output_exists: true, output_size_bytes: 10, ...more });
const rowOf = (line, n = 0) => renderRow(line.renders[n], { codecName, now: NOW });

/** The take's row with what its Status and button say, `work` being its renders'. */
const takeOf = (line, work = null) => ({ ...takeRow(line, NOW), ...takeWork(line, work) });

describe('a take', () => {
  it('has its name, date, what it was made with, whether it was rendered, and its folder', () => {
    expect(takeOf(lineOf(TAKE, { exists: true, renders: [video()] }))).toMatchObject({
      name: 'take0003', date: 'Dec 18, 18:00', madeWith: 'OBS, 120 fps', status: 'Rendered', gone: false, folder: 'D:/caps/s1/take0003', notes: [],
    });
    // No date recorded: its session folder's name has one.
    expect(takeOf(lineOf({ take_folder: 'D:/session_20261218_180000/take0003' }, undefined)).date).toBe('Dec 18, 18:00');
    expect(takeOf(lineOf(TAKE, { exists: true, renders: [] })).status).toBe('Not rendered');
    // Only a finished render of the picture makes it one.
    expect(takeOf(lineOf(TAKE, { exists: true, renders: [video({ stream: 'hud:hudcolor' })] })).status).toBe('Not rendered');
    expect(takeOf(lineOf(TAKE, { exists: true, renders: [video({ outcome: 'failed' })] })).status).toBe('Not rendered');
  });

  it('says its size where it was kept', () => {
    const sized = (width, height) => takeOf(lineOf({ ...TAKE, settings: { width, height } }, undefined)).madeWith;
    expect(sized(1920, 1080)).toBe('OBS, 1920×1080, 120 fps');
    expect(sized(0, 0)).toBe('OBS, 120 fps');
  });

  it('renders, and again once it has a video, but not while it does', () => {
    const line = lineOf(TAKE, { exists: true, renders: [] });
    const rendered = lineOf(TAKE, { exists: true, renders: [video()] });
    expect(takeOf(line).action).toMatchObject({ id: 'render', label: 'Render', title: '' });
    expect(takeOf(rendered).action).toMatchObject({ id: 'render', label: 'Render again' });
    expect(takeOf(line, { kind: 'starting' }).action.off).toBe(true);
    expect(takeOf(rendered, { kind: 'rendering', percent: 45 })).toMatchObject({ status: 'Rendering, 45%', action: { id: 'cancel' } });
    expect(takeOf(line, { kind: 'queued' })).toMatchObject({ status: 'Waiting to render', action: { id: 'cancel' } });
    expect(takeOf(line, { kind: 'failed' })).toMatchObject({ status: 'Render failed', problem: true, action: { label: 'Render again', title: '' } });
  });

  it('that is for Blender, or whose folder is not there, has nothing to render', () => {
    expect(takeOf(lineOf({ ...TAKE, capture_mode: 'agr' }, { exists: true, renders: [] })).action).toBe(null);
    [{ exists: false, renders: [] }, undefined, null].forEach((state) => expect(takeOf(lineOf(TAKE, state)).action).toBe(null));
  });

  it('that is gone from its place, or that nothing was found out of, says so and has no folder to open', () => {
    expect(takeOf(lineOf(TAKE, { exists: false, renders: [] }))).toMatchObject({ status: 'Moved or deleted', gone: true, folder: null });
    expect(takeOf(lineOf(TAKE, undefined))).toMatchObject({ status: 'Checking…', gone: false, folder: null });
    expect(takeOf(lineOf(TAKE, null))).toMatchObject({ status: 'Not checked', folder: null });
  });

  it('from before Studio kept them says what was not saved', () => {
    const row = takeOf(lineOf(null, undefined));
    expect(row).toMatchObject({ date: 'Not saved', madeWith: 'Not saved', status: 'Folder not saved', folder: null });
    expect(row.settings).toMatch(/^Captured with: settings not saved\n/);
  });

  it('shared with another highlight names it', () => {
    expect(takeRow(lineOf(TAKE, { exists: true, renders: [] }, [ME, OTHER]), NOW).notes[0].text).toBe('Shared with Ann at 0:12');
  });
});

describe('a render', () => {
  it('has its file, date, codec, size and the video to show', () => {
    expect(rowOf(lineOf(TAKE, { exists: true, renders: [video()] }))).toMatchObject({
      name: 'a_v2.mov', date: 'Dec 20, 10:15', madeWith: 'ProRes 422 HQ, 60 fps', status: '10 B', gone: false, video: 'E:/out/a_v2.mov', notes: [],
    });
  });

  it('whose video is gone says so, with none to show', () => {
    expect(rowOf(lineOf(TAKE, { exists: true, renders: [video({ output_exists: false })] }))).toMatchObject({ status: 'Moved or deleted', gone: true, video: null });
  });

  it('that failed or was cut off has no file, and why it failed', () => {
    const line = lineOf(TAKE, { exists: true, renders: [video({ outcome: 'started', output_path: '' }), video({ started_unix_ms: at(12, 21, 9, 0), outcome: 'failed', error: 'boom', output_path: '' })] });
    expect(rowOf(line, 0)).toMatchObject({ name: 'No video', status: 'Failed', problem: true, notes: [{ text: 'boom' }], video: null });
    expect(rowOf(line, 1)).toMatchObject({ name: 'No video', status: 'Interrupted', problem: false, notes: [] });
  });

  it('that is running is not one that was cut off', () => {
    const [render] = lineOf(TAKE, { exists: true, renders: [video({ outcome: 'started', output_path: '' })] }).renders;
    expect(renderRow(render, { codecName, now: NOW, running: true })).toMatchObject({ name: 'No video', status: 'Rendering…' });
  });

  it('that keeps the capture, has arguments of its own or stops short says that', () => {
    expect(rowOf(lineOf(TAKE, { exists: true, renders: [video({ codec: 'source_copy' })] })).madeWith).toBe('Kept as captured');
    const notes = rowOf(lineOf(TAKE, { exists: true, renders: [video({ codec: 'custom', custom_codec_args: '-c:v mpeg4', stops_short: { frames: 5, of: 9 } })] })).notes;
    expect(notes.map(({ text }) => text)).toEqual(['-c:v mpeg4', 'stops at frame 5 of 9']);
  });
});

describe('the takes that fold', () => {
  const standing = (...states) => states.map((status, i) => ({ takeKey: `s/take${9 - i}`, status }));
  const mb = (bytes) => `${bytes} MB`;

  it('are all but the newest on the disk', () => {
    const lines = standing('exists', 'exists', 'gone');
    expect(foldTakes(lines)).toEqual({ main: lines[0], folded: lines.slice(1) });
    const lost = standing('gone', 'exists', 'exists');
    expect(foldTakes(lost)).toEqual({ main: lost[1], folded: [lost[0], lost[2]] });
    // Just captured: not asked about yet.
    const fresh = standing('checking', 'exists');
    expect(foldTakes(fresh).main).toBe(fresh[0]);
    const none = standing('gone', 'unknown');
    expect(foldTakes(none).main).toBe(none[0]);
    expect(foldTakes(standing('exists')).folded).toEqual([]);
  });

  it('are counted, with their size once it is known', () => {
    expect(foldedWords(standing('exists', 'exists', 'gone'), null, mb)).toBe('2 older takes');
    expect(foldedWords(standing('exists', 'exists', 'gone'), 14, mb)).toBe('2 older takes, 14 MB');
    expect(foldedWords(standing('exists', 'exists'), 3, mb)).toBe('1 older take, 3 MB');
    // One of them is newer.
    expect(foldedWords(standing('gone', 'exists', 'exists'), 3, mb)).toBe('2 other takes, 3 MB');
  });

  it('say when none of them is there any more', () => {
    expect(foldedWords(standing('exists', 'gone'), null, mb)).toBe('1 older take, moved or deleted');
    expect(foldedWords(standing('exists', 'gone', 'gone'), null, mb)).toBe('2 older takes, all moved or deleted');
    expect(foldedWords(standing('exists', 'gone', 'unknown'), null, mb)).toBe('2 older takes');
  });
});
