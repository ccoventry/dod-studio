import { describe, it, expect } from 'vitest';
import { killsSentFor } from './batch_highlights.js';
import { carryCapturedRange, changedSinceCapture, killRangeOf } from './captured_range.js';
import { applyCaughtUpBatch } from './batch_catch_up.js';
import { createDispatches } from './capture_pane_logic.js';
import { moveWork, moveWorkWinning } from './covered_demo_work.js';
import { stateHtml } from './highlight_card.js';
import { matchRescanHighlights, applyRescanWork } from './rescan_carry.js';
import { applyMatchedWork } from './set_aside_work.js';
import { matchSplitHighlights } from './split_carry.js';
import { markBlockCaptured, setStatusByHand, streakUid } from './take_index.js';
import { STRINGS } from './strings.js';

const PATH = 'C:/demos/a.dem';
const KILLS = [[100, 1, 'K98'], [200, 3, 'K98'], [300, 5, 'BAR'], [400, 7, 'BAR']];
const highlight = (extra = {}) => ({ player_index: 3, target_player: 'm00cat', kills: KILLS, status: 'Pending', ...extra });

/** Sends `streak` in a batch, changes it with `meanwhile` while the batch captures it, and
 *  marks its take as the finished batch does. */
function capture(streak, meanwhile = {}, takeKey = 's/b0', takeIndex = {}) {
  const dispatches = createDispatches();
  dispatches.add({ sessionId: 's', streaks: [streak], demoPaths: [PATH] });
  dispatches.sent({ session_id: 's' });
  Object.assign(streak, meanwhile);
  return markBlockCaptured({ take_key: takeKey, source_streak_indices: [0] }, dispatches.of('s'), takeIndex);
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

  /** Studio's next start catches up on session `session`, which captured `streak`. */
  const catchUp = (streak, session, takeIndex) => applyCaughtUpBatch(
    { session_id: session, streak_uids: [streakUid(PATH, streak)], blocks: [{ take_key: `${session}/b0`, captured: true, source_streak_indices: [0] }] },
    [{ path: PATH, streaks: [streak] }],
    takeIndex,
  );

  it('is unknown after a batch caught up on, which says nothing', () => {
    const streak = highlight();
    capture(streak, { end_index: 1 });
    catchUp(streak, 't', {});
    expect(streak.capturedRange).toBeUndefined();
    expect(word(streak)).toBe('');
  });

  it('stays on a clip marked live, when its batch is caught up on', () => {
    const streak = highlight();
    const takeIndex = {};
    capture(streak, { end_index: 1 }, 's/b0', takeIndex);
    catchUp(streak, 's', takeIndex);
    expect(word(streak)).toBe('changed since');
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

  it('not to a copy cut short that lacks some of the kills of the take', () => {
    const [from, to] = [highlight(), highlight({ status: undefined, kills: KILLS.slice(0, 3) })];
    capture(from);
    moveWork(from, to, 0);
    expect(to.status).toBe('Captured');
    expect(word(to)).toBe('');
  });

  it('with the status that wins, when the user chose the original\'s work over a piece\'s own', () => {
    // Rendered as it is, over a piece captured with all three; and changed since, over a piece with a note alone.
    const cases = [
      [{ status: 'Rendered', start_index: 1, end_index: 2, capturedRange: { start: 1, end: 2 } }, { status: 'Captured', start_index: 0, end_index: 2, capturedRange: { start: 0, end: 2 } }, ''],
      [{ status: 'Captured', start_index: 0, end_index: 0, capturedRange: { start: 0, end: 2 } }, { status: undefined, notes: 'mine' }, 'changed since'],
    ];
    cases.forEach(([original, piece, said]) => {
      const [from, to] = [highlight(original), highlight(piece)];
      moveWorkWinning(from, to, 0);
      expect(to.capturedRange).toEqual(original.capturedRange);
      expect(word(to)).toBe(said);
    });
  });

  it('and is forgotten where the take it came with has none', () => {
    const to = captured();
    carryCapturedRange(highlight(), to, 0);
    expect(to.capturedRange).toBeUndefined();
  });
});

describe('a scan that draws the lives another way', () => {
  const demo = (streaks) => ({ path: PATH, map_name: 'dod_anzio', tickrate: 100, streaks });
  /** `streaks` scanned again as `fresh`, each a list of kills; the fresh highlights. */
  const rescan = (streaks, fresh, previous = demo(streaks)) => {
    const now = demo(fresh.map((kills) => highlight({ kills, status: undefined })));
    applyMatchedWork(previous, matchRescanHighlights(previous, now));
    return now.streaks;
  };
  const kill = (n) => [n * 100, n * n, 'K98'];
  const life = (from, to) => Array.from({ length: to - from + 1 }, (_, i) => kill(from + i));
  /** Kills `from` to `to`, captured with places `range`, whose range is then `now`. */
  const captured = (from, to, range = {}, now = {}) => {
    const streak = highlight({ kills: life(from, to), ...range });
    capture(streak, now);
    return streak;
  };
  const kills = (streak) => changedSinceCapture(streak)?.title.match(/kills? [\d–]+/)[0];

  it('one with a kill more in front keeps the word, on the same kills', () => {
    const [to] = rescan([captured(2, 5, {}, { start_index: 1 })], [life(1, 5)]);
    expect(to.capturedRange).toEqual({ start: 1, end: 4 });
    expect(kills(to)).toBe('kills 2–5');
    expect(word(rescan([captured(2, 5)], [life(1, 5)])[0])).toBe('');
  });

  it('one with as many kills, but others, is not said to have changed', () => {
    const unchanged = captured(1, 3, { start_index: 1, end_index: 2 });
    const [, to] = rescan([unchanged], [life(1, 1), life(2, 4)]);
    expect([to.status, to.start_index, to.end_index]).toEqual(['Captured', 0, 1]);
    expect(word(to)).toBe('');
    const [, changed] = rescan([captured(1, 3, { start_index: 1, end_index: 2 }, { end_index: 1 })], [life(1, 1), life(2, 4)]);
    expect(kills(changed)).toBe('kills 1–2');
  });

  it('a take whose kills are now in two highlights says nothing', () => {
    const [one, two] = rescan([captured(1, 5, {}, { start_index: 1 })], [life(1, 2), life(3, 5)]);
    expect(two.status).toBe('Captured');
    expect([word(one), word(two)]).toEqual(['', '']);
  });

  it('work set aside that joins a longer highlight says it only of a real change', () => {
    const joined = (now) => {
      const aside = captured(4, 6, {}, now);
      const row = { ...demo([highlight({ kills: life(1, 3), status: 'Pending', notes: 'mine' })]), setAside: [aside] };
      return rescan(row.streaks, [life(1, 6)], row)[0];
    };
    const same = joined({});
    expect([same.status, same.start_index, same.end_index]).toEqual(['Captured', 3, 5]);
    expect(word(same)).toBe('');
    expect(kills(joined({ end_index: 1 }))).toBe('kills 4–6');
  });
});

it('a Kill Range past the last kill, or none, is the kills there are', () => {
  expect(killRangeOf(highlight())).toEqual({ start: 0, end: 3 });
  expect(killRangeOf(highlight({ start_index: 9, end_index: 9 }))).toEqual({ start: 3, end: 3 });
  expect(killRangeOf({ kills: [] })).toBe(null);
});

// A split, a repair or a rescan can end while the batch captures (batch_highlights.js):
// the clip is then marked on another highlight, whose kills can be numbered another way.
describe('a clip whose highlight was replaced while its batch ran', () => {
  const lives = (path, ...runs) => ({
    path, map_name: 'dod_anzio', tickrate: 100, splitIndex: 0,
    // Unevenly spaced, so a run of kills fits one place only.
    streaks: runs.map(([first, last]) => highlight({ status: undefined, kills: Array.from({ length: last - first + 1 }, (_, i) => [(first + i) * 100, (first + i) ** 2, 'K98']) })),
  });
  const ofKills = (start, end) => ({ start_index: start, end_index: end });
  const send = (demo, id = 's', dispatches = createDispatches()) => {
    dispatches.add({ sessionId: id, streaks: [...demo.streaks], demoPaths: demo.streaks.map(() => demo.path) });
    dispatches.sent({ session_id: id });
    return dispatches;
  };
  const mark = (dispatches, id = 's', i = 0) => markBlockCaptured({ take_key: `${id}/b${i}`, source_streak_indices: [i] }, dispatches.of(id), {});
  const repair = (demo, repaired) => { applyMatchedWork(demo, matchSplitHighlights(demo, [repaired])); return repaired; };
  const rescan = (demo, again) => { applyRescanWork(demo, matchRescanHighlights(demo, again)); return again; };

  it('goes by the same kills in the new one, whatever its range was at the swap', () => {
    // Kills 1-2 sent; the range moved to 3-4 or widened; a kill found in front.
    [ofKills(2, 3), ofKills(0, 3), {}].forEach((edit) => {
      const demo = lives(PATH, [1, 5]);
      Object.assign(demo.streaks[0], { selected: true }, ofKills(0, 1));
      const dispatches = send(demo);
      Object.assign(demo.streaks[0], edit);
      const [now] = repair(demo, lives('C:/demos/a_repaired.dem', [0, 5])).streaks;
      mark(dispatches);
      expect([now.status, now.capturedRange]).toEqual(['Captured', { start: 1, end: 2 }]);
      expect(word(now)).toBe('end_index' in edit ? 'changed since' : '');
      Object.assign(now, ofKills(1, 2));
      expect(word(now)).toBe('');
    });
  });

  it('keeps the word a clip marked as it landed has, when its batch ends after the swap', () => {
    const demo = lives(PATH, [1, 5]);
    Object.assign(demo.streaks[0], { selected: true }, ofKills(0, 1));
    const dispatches = send(demo);
    mark(dispatches);
    Object.assign(demo.streaks[0], ofKills(2, 3));
    const [now] = repair(demo, lives('C:/demos/a_repaired.dem', [0, 5])).streaks;
    mark(dispatches);
    expect(changedSinceCapture(now).title).toContain('kills 2–3');
  });

  it('says nothing when a second swap cut the life in two', () => {
    const demo = lives(PATH, [1, 5]);
    demo.streaks[0].selected = true;
    const dispatches = send(demo);
    const repaired = repair(demo, lives('C:/demos/a_repaired.dem', [1, 5]));
    const cut = rescan(repaired, lives(repaired.path, [1, 2], [3, 5]));
    mark(dispatches);
    expect(cut.streaks.map((s) => [s.capturedRange, word(s)])).toEqual([[undefined, ''], [undefined, '']]);
  });

  it('keeps a range inside its highlight when two swaps cut the lives differently', () => {
    const demo = lives(PATH, [2, 4], [5, 6], [7, 8]);
    demo.streaks[2].selected = true;
    const dispatches = createDispatches();
    dispatches.add({ sessionId: 's', streaks: demo.streaks.slice(0, 2), demoPaths: [PATH, PATH] });
    dispatches.sent({ session_id: 's' });
    const once = rescan(demo, lives(PATH, [2, 4], [5, 8], [9, 9]));
    const twice = rescan(once, lives(PATH, [2, 6], [7, 8]));
    [0, 1].forEach((i) => mark(dispatches, 's', i));
    twice.streaks.forEach((s) => {
      const { start, end } = killRangeOf(s);
      expect([s.start_index ?? 0, s.end_index ?? s.kills.length - 1]).toEqual([start, end]);
      expect(start).toBeGreaterThanOrEqual(0);
      expect(end).toBeLessThan(s.kills.length);
    });
  });

  it('gives a life cut by one swap and whole after the next all its kills', () => {
    const demo = lives(PATH, [1, 5]);
    const dispatches = createDispatches();
    dispatches.add({ sessionId: 's', streaks: [...demo.streaks], demoPaths: [PATH] });
    dispatches.sent({ session_id: 's' });
    const cut = rescan(rescan(demo, lives(PATH, [1, 5])), lives(PATH, [1, 3], [4, 5]));
    // Cut, the range the batch was sent for stays within the kills that are left.
    expect(killsSentFor(cut.streaks[0])).toEqual({ start_index: 0, end_index: 2 });
    const whole = rescan(cut, lives(PATH, [1, 5]));
    mark(dispatches, 's', 0);
    expect(killRangeOf(whole.streaks[0])).toEqual({ start: 0, end: 4 });
  });

  it('says nothing of two clips whose highlights became one', () => {
    const demo = lives(PATH, [1, 2], [3, 5]);
    const dispatches = send(demo);
    const [one] = repair(demo, lives('C:/demos/a_repaired.dem', [1, 5])).streaks;
    [0, 1].forEach((i) => mark(dispatches, 's', i));
    expect([one.status, one.capturedRange, word(one)]).toEqual(['Captured', undefined, '']);
  });

  it('goes by its own batch when an earlier one is checked after the next was sent', () => {
    const demo = lives(PATH, [1, 5]);
    Object.assign(demo.streaks[0], { selected: true }, ofKills(0, 1));
    const dispatches = send(demo);
    const repaired = repair(demo, lives('C:/demos/a_repaired.dem', [0, 5]));
    send(repaired, 'next', dispatches);
    mark(dispatches);
    expect([repaired.streaks[0].capturedRange, word(repaired.streaks[0])]).toEqual([{ start: 1, end: 2 }, '']);
  });
});
