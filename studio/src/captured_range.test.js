import { describe, it, expect } from 'vitest';
import { carryCapturedRange, changedSinceCapture, killRangeOf } from './captured_range.js';
import { applyCaughtUpBatch } from './batch_catch_up.js';
import { createDispatches } from './capture_pane_logic.js';
import { moveWork } from './covered_demo_work.js';
import { stateHtml } from './highlight_card.js';
import { matchRescanHighlights, applyRescanWork } from './rescan_carry.js';
import { markBlockCaptured, setStatusByHand, streakUid } from './take_index.js';
import { STRINGS } from './strings.js';

const PATH = 'C:/demos/a.dem';
const KILLS = [[100, 1, 'K98'], [200, 3, 'K98'], [300, 5, 'BAR'], [400, 7, 'BAR']];
const highlight = (extra = {}) => ({ player_index: 3, target_player: 'm00cat', kills: KILLS, status: 'Pending', ...extra });

/** Sends `streak` in a batch, changes it with `meanwhile` while the batch captures it, and
 *  marks its take as the finished batch does. */
function capture(streak, meanwhile = {}, takeKey = 's/b0') {
  const dispatches = createDispatches();
  dispatches.add({ sessionId: 's', streaks: [streak], demoPaths: [PATH] });
  dispatches.sent({ session_id: 's' });
  Object.assign(streak, meanwhile);
  return markBlockCaptured({ take_key: takeKey, source_streak_indices: [0] }, dispatches.of('s'), {});
}

const word = (streak) => changedSinceCapture(streak)?.label ?? '';

describe('a Kill Range changed since the capture', () => {
  it('while the batch captured it: the clip is Captured, and its row says so', () => {
    const streak = highlight();
    capture(streak, { start_index: 1, end_index: 3 });
    expect(streak.status).toBe('Captured');
    expect(word(streak)).toBe('changed since');
    expect(changedSinceCapture(streak).title).toContain('kills 1–4');
  });

  it('is not said of a clip captured as it is, and once its range is put back', () => {
    const streak = highlight({ start_index: 0, end_index: 1 });
    capture(streak);
    expect(word(streak)).toBe('');
    streak.end_index = 2;
    expect(word(streak)).toBe('changed since');
    streak.end_index = 1;
    expect(word(streak)).toBe('');
  });

  it('goes when the clip is captured again, which redraws the row though its status stays', () => {
    const streak = highlight();
    capture(streak, { start_index: 2 });
    expect(capture(streak, {}, 's/b1')).toEqual({ advanced: 0, markCleared: true });
    expect(word(streak)).toBe('');
    // A Rendered one too, whose status a new take leaves alone.
    streak.status = 'Rendered';
    streak.start_index = 0;
    expect(word(streak)).toBe('changed since');
    expect(capture(streak, {}, 's/b2').markCleared).toBe(true);
    expect([word(streak), streak.status]).toEqual(['', 'Rendered']);
  });

  it('is not said of a highlight back to Pending, of a status set by hand, or where the range was never kept', () => {
    const streak = highlight();
    capture(streak, { end_index: 1 });
    expect(word({ ...streak, status: 'Pending' })).toBe('');
    expect(word(highlight({ status: 'Captured', end_index: 1 }))).toBe('');
    setStatusByHand(streak, 'Captured');
    expect(word(streak)).toBe('');
  });

  it('names one kill as one', () => {
    const streak = highlight({ start_index: 2, end_index: 2 });
    capture(streak, { end_index: 3 });
    expect(changedSinceCapture(streak).title).toBe(STRINGS.HIGHLIGHTS.changedSinceTitle(3, 3));
    expect(changedSinceCapture(streak).title).toContain('kill 3.');
  });

  it('shows in the status box, with its tooltip', () => {
    const streak = highlight();
    expect(stateHtml(streak)).not.toContain('highlight-changed-since');
    capture(streak, { end_index: 1 });
    expect(stateHtml(streak)).toContain(`title="${changedSinceCapture(streak).title}">changed since</span>`);
  });

  it('is still said after the project is saved and opened', () => {
    const streak = highlight();
    capture(streak, { end_index: 1 });
    expect(word(JSON.parse(JSON.stringify(streak)))).toBe('changed since');
  });

  it('is unknown after a batch caught up on, which says nothing', () => {
    const streak = highlight();
    capture(streak, { end_index: 1 });
    const batch = { session_id: 't', streak_uids: [streakUid(PATH, streak)], blocks: [{ take_key: 't/b0', captured: true, source_streak_indices: [0] }] };
    applyCaughtUpBatch(batch, [{ path: PATH, streaks: [streak] }], {});
    expect(streak.capturedRange).toBeUndefined();
    expect(word(streak)).toBe('');
  });
});

describe('the captured range moves with the status', () => {
  const captured = () => {
    const streak = highlight();
    capture(streak, { start_index: 1 });
    return streak;
  };
  const demo = (streak) => ({ path: PATH, map_name: 'dod_anzio', tickrate: 100, streaks: [streak] });

  it('over a rescan', () => {
    const [from, to] = [captured(), highlight({ status: undefined })];
    applyRescanWork(demo(from), matchRescanHighlights(demo(from), demo(to)));
    expect(word(to)).toBe('changed since');
  });

  it('to the same highlight in another copy, on the same kills', () => {
    const [from, to] = [captured(), highlight({ status: undefined, kills: [[50, 0.5, 'Colt'], ...KILLS] })];
    moveWork(from, to, 1);
    expect(to.capturedRange).toEqual({ start: 1, end: 4 });
    expect(word(to)).toBe('changed since');
  });

  it('and is forgotten where the take it came with has none', () => {
    const to = captured();
    carryCapturedRange(highlight(), to, 0);
    expect(to.capturedRange).toBeUndefined();
  });
});

it('a Kill Range past the last kill, or none, is the kills there are', () => {
  expect(killRangeOf(highlight())).toEqual({ start: 0, end: 3 });
  expect(killRangeOf(highlight({ start_index: 9, end_index: 9 }))).toEqual({ start: 3, end: 3 });
  expect(killRangeOf({ kills: [] })).toBe(null);
});
