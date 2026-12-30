import { describe, it, expect } from 'vitest';
import { capturesOf, describeCapture } from './capture_history_logic.js';
import { recordCapture } from './take_record.js';
import { renderRow, takeRow, takesCount } from './clip_takes_rows.js';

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

describe('a take', () => {
  it('has its name, date, what it was made with, whether it was rendered, and its folder', () => {
    expect(takeRow(lineOf(TAKE, { exists: true, renders: [video()] }), NOW)).toMatchObject({
      name: 'take0003', date: 'Dec 18, 18:00', madeWith: 'OBS, 120 fps', status: 'Rendered', gone: false, folder: 'D:/caps/s1/take0003', notes: [],
    });
    expect(takeRow(lineOf(TAKE, { exists: true, renders: [] }), NOW).status).toBe('Not rendered');
    // Only a finished render of the picture makes it one.
    expect(takeRow(lineOf(TAKE, { exists: true, renders: [video({ stream: 'hud:hudcolor' })] }), NOW).status).toBe('Not rendered');
    expect(takeRow(lineOf(TAKE, { exists: true, renders: [video({ outcome: 'failed' })] }), NOW).status).toBe('Not rendered');
  });

  it('that was deleted, or that nothing was found out of, says so and has no folder to open', () => {
    expect(takeRow(lineOf(TAKE, { exists: false, renders: [] }), NOW)).toMatchObject({ status: 'Take deleted', gone: true, folder: null });
    expect(takeRow(lineOf(TAKE, undefined), NOW)).toMatchObject({ status: 'Checking…', gone: false, folder: null });
    expect(takeRow(lineOf(TAKE, null), NOW)).toMatchObject({ status: 'Not checked', folder: null });
  });

  it('from before Studio kept them says what was not saved', () => {
    const row = takeRow(lineOf(null, undefined), NOW);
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

it('counts every take and video listed, the ones that are gone too, and no failed render', () => {
  const rendered = lineOf(TAKE, { exists: false, renders: [video(), video({ started_unix_ms: 1, output_exists: false }), video({ started_unix_ms: 2, outcome: 'failed' })] });
  expect(takesCount([rendered, lineOf(TAKE, undefined)])).toBe('2 takes, 2 videos');
  expect(takesCount([lineOf(TAKE, undefined)])).toBe('1 take');
});
