import { describe, it, expect } from 'vitest';
import { takesPlace, wasSent } from './batch_highlights.js';
import { markBlockCaptured } from './take_index.js';
import { batchMarkedText, checkChangedProject, createDispatches, pointAtQueue } from './capture_pane_logic.js';

describe('createDispatches', () => {
  it('reads a report against the batch it is about, past the starts that came to nothing since', () => {
    const dispatches = createDispatches();
    const sent = ['s1', 's2', 's3', 's4', 's5'].map((sessionId) => ({ sessionId }));
    sent.forEach(dispatches.add);
    expect(sent.map(({ sessionId }) => dispatches.of(sessionId))).toEqual(sent);
    expect(dispatches.of('another window')).toBeNull();
    expect(dispatches.of(undefined)).toBeNull();
  });
});

describe('pointAtQueue', () => {
  const highlight = (tick) => ({ player_index: 1, start_tick: tick, end_tick: tick + 1 });
  const sentFrom = (demo, dispatches = createDispatches()) => {
    const dispatch = { sessionId: 's', streaks: [...demo.streaks], demoPaths: demo.streaks.map(() => demo.path) };
    dispatches.add(dispatch);
    return { dispatches, dispatch };
  };

  it('finds one taken out and added again, and follows it through a split after that', () => {
    const [first, again, piece] = ['a.dem', 'a.dem', 'a_map1.dem'].map((path) => ({ path, streaks: [highlight(5)] }));
    const { dispatches, dispatch } = sentFrom(first);
    pointAtQueue(dispatch, [again]);
    expect(dispatch.streaks[0]).toBe(again.streaks[0]);
    expect(wasSent(again.streaks[0])).toBe(true);
    takesPlace({ from: again.streaks[0], to: piece.streaks[0], piece, start_index: 0, end_index: 0 });
    pointAtQueue(dispatches.of('s'), [piece]);
    expect(dispatch.streaks[0]).toBe(piece.streaks[0]);
    expect(dispatch.demoPaths).toEqual(['a_map1.dem']);
  });

  // A demo taken out and added again mid-batch, its highlight's take marked: `[start_index, end_index]` then.
  const markedAfterAdding = (sent, again) => {
    const kills = (n) => Array.from({ length: n }, (_, i) => [i === n - 1 ? 99 : 5 + i, 1, 'K98']);
    const [was, now] = [sent, again].map(({ count, ...range }) => ({ ...highlight(5), kills: kills(count), ...range }));
    const { dispatch } = sentFrom({ path: 'a.dem', streaks: [was] });
    pointAtQueue(dispatch, [{ path: 'a.dem', streaks: [now] }]);
    markBlockCaptured({ take_key: 's/b0', source_streak_indices: [0] }, dispatch);
    expect(now.status).toBe('Captured');
    return [now.start_index ?? 0, now.end_index ?? now.kills.length - 1];
  };

  it('takes the Kill Range it was sent with to one added again', () => {
    expect(markedAfterAdding({ count: 3, start_index: 1, end_index: 1 }, { count: 3 })).toEqual([1, 1]);
    expect(markedAfterAdding({ count: 3 }, { count: 3, start_index: 1, end_index: 2 })).toEqual([1, 2]);
  });

  it('keeps every kill of one added again whose scan has more of them', () => {
    expect(markedAfterAdding({ count: 3 }, { count: 4 })).toEqual([0, 3]);
  });

  it('finds one a rescan set aside with its demo', () => {
    const demo = { path: 'a.dem', streaks: [highlight(5)] };
    const { dispatch } = sentFrom(demo);
    const aside = highlight(5);
    pointAtQueue(dispatch, [{ path: 'a.dem', streaks: [], setAside: [aside] }]);
    expect(dispatch.streaks[0]).toBe(aside);
  });

  it('leaves highlights still in the queue, and those gone from it, as they are, and says where a demo is now', () => {
    const demo = { path: 'a.dem', streaks: [highlight(5), highlight(9)] };
    const { dispatch } = sentFrom(demo);
    const [kept, gone] = demo.streaks;
    // Pointed at a file that moved: the same highlight, under another path.
    pointAtQueue(dispatch, [{ path: 'moved/a.dem', streaks: [kept] }]);
    expect(dispatch.streaks).toEqual([kept, gone]);
    expect(dispatch.streaks[0]).toBe(kept);
    expect(dispatch.demoPaths).toEqual(['moved/a.dem', 'a.dem']);
    expect(() => pointAtQueue(null, [demo])).not.toThrow();
  });
});

describe('checkChangedProject', () => {
  const nothing = { advanced: 0, markCleared: false, captured: 0 };

  it('is so for a Captured clip captured again: only its new take is new', () => {
    const streak = { player_index: 1, start_tick: 1, end_tick: 2, status: 'Captured' };
    const dispatch = { sessionId: 's', streaks: [streak], demoPaths: ['d1'] };
    const takeIndex = {};
    const marked = markBlockCaptured({ take_key: 's/b0', source_streak_indices: [0] }, dispatch, takeIndex);
    expect(marked).toEqual({ advanced: 0, markCleared: false });
    expect(takeIndex['s/b0']).toHaveLength(1);
    expect(checkChangedProject({ ...marked, captured: 1 }, dispatch)).toBe(true);
  });

  it('is so when a status moved or a hand-set mark went', () => {
    expect(checkChangedProject({ ...nothing, advanced: 1 }, null)).toBe(true);
    expect(checkChangedProject({ ...nothing, markCleared: true }, null)).toBe(true);
  });

  it("isn't so when nothing was captured, or for another window's batch", () => {
    expect(checkChangedProject(nothing, { sessionId: 's' })).toBe(false);
    expect(checkChangedProject({ ...nothing, captured: 1 }, null)).toBe(false);
  });
});

describe('batchMarkedText (#1667)', () => {
  const block = (i) => ({ take_key: `s/b${i}`, source_streak_indices: [i] });
  const newDispatch = () => ({ sessionId: 's', streaks: [1, 2, 3].map((n) => ({ player_index: 1, start_tick: n, end_tick: n + 1 })), demoPaths: ['d1', 'd1', 'd1'] });

  it('counts the highlights marked per clip as well as at the end', () => {
    const dispatch = newDispatch();
    [0, 1].forEach((i) => markBlockCaptured(block(i), dispatch, {}));
    [0, 1, 2].forEach((i) => markBlockCaptured(block(i), dispatch, {}));
    expect(batchMarkedText(dispatch)).toBe(' 3 highlights marked Captured.');
  });

  it('counts a highlight once when its status was reset between the two passes', () => {
    const dispatch = newDispatch();
    markBlockCaptured(block(0), dispatch, {});
    delete dispatch.streaks[0].status;
    [0, 1, 2].forEach((i) => markBlockCaptured(block(i), dispatch, {}));
    expect(batchMarkedText(dispatch)).toBe(' 3 highlights marked Captured.');
  });

  it('says nothing when no highlight was marked', () => {
    expect(batchMarkedText(newDispatch())).toBe('');
  });

  it('says nothing without a dispatch', () => {
    expect(batchMarkedText(null)).toBe('');
  });
});
