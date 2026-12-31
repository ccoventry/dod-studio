import { describe, it, expect } from 'vitest';
import { againLabel, captureWords, endWords, isNotReached, leftText, renderCounts, renderWords, saysStatusLine } from './clips_batch_words.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_BATCH;
const names = { a: 'avalanche_6k', b: 'flash_4k' };
const words = (run, more = {}) => captureWords({
  run: run && { stage: 'capturing', left: null, stopping: false, ...run }, position: { n: 3, total: 9, uids: ['a'] },
  nameOf: (uid) => names[uid] ?? '', now: 60_000, ...more,
});
const rows = (captured, failed = 0, notReached = 0) => [
  ...Array(captured).fill({ captured: true, status: 'ok' }),
  ...Array(failed).fill({ captured: false, status: 'failed' }),
  ...Array(notReached).fill({ captured: false, status: 'not_reached' }),
];
const batch = (more) => ({ kind: 'completed', outcome: 'Completed.', obsLine: '', ms: 18 * 60_000, rows: rows(7, 2), ...more });

describe('the strip while the game captures', () => {
  it('says the step until the clips are counted', () => {
    expect(words(null)).toEqual({ title: S.GETTING_READY, detail: '' });
    expect(words({ stage: 'preparing' }).title).toBe(S.GETTING_READY);
    expect(words({ stage: 'starting' }).title).toBe(S.STARTING_GAME);
    expect(words({ stage: 'loading' }).title).toBe(S.LOADING_DEMO);
    expect(words({ stage: 'checking' }).title).toBe(S.CHECKING_TAKES);
    expect(words({ test: true })).toEqual({ title: S.TEST, detail: '' });
  });

  it('says which clip, its name and the time left, counted down since it was told', () => {
    expect(words({ left: { seconds: 300, at: 0 } })).toEqual({ title: 'Capturing 3 of 9', detail: 'avalanche_6k, about 4 min left' });
    expect(words({ left: { seconds: 70, at: 0 } }).detail).toBe('avalanche_6k, under a minute left');
    expect(words({}).detail).toBe('avalanche_6k');
    // The time was the whole batch's.
    expect(words({ left: { seconds: 300, at: 0 }, stopping: true }).detail).toBe('avalanche_6k');
  });

  it('says that it waits for room before the next clip, and that a stop leaves that one out', () => {
    expect(words({}, { held: true })).toEqual({ title: 'Waiting to capture 3 of 9', detail: 'avalanche_6k' });
    expect(words({ stage: 'loading' }, { held: true }).title).toBe('Waiting to capture 3 of 9');
    expect(words({ stopping: true, stopsHere: true }, { held: true })).toEqual({ title: S.STOPPING_HERE, detail: '' });
    expect(words({ stage: 'checking', stopsHere: true }).title).toBe(S.CHECKING_TAKES);
  });

  it("leaves Capture's own line out until it says what the batch waits for", () => {
    const run = { stage: 'capturing', test: false, room: null, stopsHere: false };
    expect(saysStatusLine(run, false)).toBe(true);
    expect(saysStatusLine({ ...run, room: 'holding' }, false)).toBe(false);
    // The game holds, and the line is still about the clip before.
    expect(saysStatusLine({ ...run, room: 'holding' }, true)).toBe(true);
    expect(saysStatusLine({ ...run, room: 'held' }, true)).toBe(false);
    // The drive to plug back in and how long is left are in the line alone (#2014).
    expect(saysStatusLine({ ...run, room: 'drive_gone' }, false)).toBe(false);
    expect(saysStatusLine({ ...run, room: 'drive_gone' }, true)).toBe(false);
    expect(saysStatusLine({ ...run, room: 'drive_gone', stopsHere: true }, true)).toBe(true);
    expect(saysStatusLine({ ...run, stage: 'loading' }, false)).toBe(false);
    expect(saysStatusLine({ ...run, test: true }, false)).toBe(false);
    expect(saysStatusLine(null, false)).toBe(false);
  });

  it('names one take of two highlights once, and a clip that is no longer listed not at all', () => {
    expect(words({}, { position: { n: 1, total: 2, uids: ['a', 'b'] } }).detail).toBe('avalanche_6k and 1 more');
    expect(words({}, { position: { n: 1, total: 2, uids: ['gone'] } }).detail).toBe('');
  });

  it('adds the renders that run beside it', () => {
    const rendering = [{ status: 'Finished' }, { status: 'Rendering' }, { status: 'Queued' }, { status: 'Cancelled' }];
    expect(words({ left: { seconds: 300, at: 0 } }, { rendering }).detail).toBe('avalanche_6k, about 4 min left, also rendering 2 of 3');
  });
});

describe('the strip while takes render', () => {
  it('counts what is done, at work and waiting', () => {
    const list = [{ status: 'Finished' }, { status: 'Error' }, { status: 'Rendering' }, { status: 'Rendering' }, { status: 'Queued' }];
    expect(renderCounts(list)).toEqual({ n: 3, total: 5, now: 2, queued: 1 });
    expect(renderWords({ rows: list, seconds: 200, names: ['x', 'y'] })).toEqual({ title: 'Rendering 3 of 5', detail: 'x and 1 more, about 3 min left' });
    expect(renderWords({ rows: [], seconds: null, names: [] }).title).toBe(S.LOOKING_FOR_TAKES);
    expect(renderWords({ rows: list, seconds: null, names: ['x'], unwatched: true }).detail).toBe('x, and the game may still be capturing');
    expect(leftText(null)).toBe('');
  });
});

describe('how the last batch ended', () => {
  it('says how many landed, how many need another go and how long it took', () => {
    expect(endWords({ batch: batch() })).toEqual({ title: '7 of 9 captured', detail: '2 need another go. Took 18 min.', note: '' });
    expect(endWords({ batch: batch({ rows: rows(9), ms: null }) }).detail).toBe('');
  });

  it("tells clips it never got to from failed ones, and says why it ended early", () => {
    const stopped = batch({ kind: 'clip_stop', outcome: 'Stopped after a clip.', rows: rows(3, 1, 5), ms: null });
    expect(endWords({ batch: stopped }).detail).toBe('Stopped after a clip. 1 needs another go. 5 not reached.');
    expect(againLabel(rows(0, 1, 5))).toBe('Capture the other 6');
    expect(againLabel(rows(0, 0, 5))).toBe('Capture the 5 left');
    expect(againLabel(rows(0, 0, 1))).toBe('Capture the one left');
    expect(againLabel(rows(0, 2))).toBe('Capture the 2 again');
    expect(againLabel(rows(0, 1))).toBe('Capture it again');
    expect(rows(1, 1, 1).map(isNotReached)).toEqual([false, false, true]);
  });

  it('says that an unplugged capture drive ended it (#2014)', () => {
    const outcome = STRINGS.BATCH_RESULTS.outcome('drive_stop');
    const stopped = batch({ kind: 'drive_stop', outcome, rows: rows(3, 1, 5), ms: null });
    expect(endWords({ batch: stopped }).detail).toBe("Stopped: the next clip's capture drive was unplugged. 1 needs another go. 5 not reached.");
  });

  it('says of one Studio did not watch only what is on disk', () => {
    const unwatched = batch({ kind: 'unwatched', outcome: STRINGS.BATCH_RESULTS.outcome('unwatched'), rows: rows(5, 1), ms: null });
    expect(endWords({ batch: unwatched })).toEqual({ title: '5 of 6 captured', detail: 'Ran while Studio was closed. 1 needs another go.', note: '' });
  });

  it('waits for the take check, or says that none comes', () => {
    expect(endWords({ batch: batch({ rows: null }) }).title).toBe(S.CHECKING_TAKES);
    const early = batch({ kind: 'cancelled', outcome: 'Cancelled.', noTakeCheck: true, line: '', rows: null });
    expect(endWords({ batch: early })).toEqual({ title: S.NOTHING_CAPTURED, detail: 'Cancelled.', note: '' });
  });

  it('adds the renders since, or says how those alone went', () => {
    const renders = { finished: 6, failed: 1, ms: 4 * 60_000 };
    expect(endWords({ batch: batch(), renders }).detail).toBe('2 need another go. Took 18 min. 6 rendered. 1 render failed.');
    expect(endWords({ renders })).toEqual({ title: '6 of 7 rendered', detail: '1 render failed. Took 4 min.', note: '' });
    expect(endWords({ renders: { finished: 0, failed: 0, ms: 1 } })).toBe(null);
    expect(endWords({})).toBe(null);
  });
});

describe("a clip's place in words", () => {
  it('counts it', () => {
    expect([1, 2, 3, 5, 11, 12, 13, 21, 111].map((n) => S.waiting(n, 200).split(' ')[1])).toEqual(['1st', '2nd', '3rd', '5th', '11th', '12th', '13th', '21st', '111th']);
  });
});
