import { describe, it, expect } from 'vitest';
import { createDispatches } from './capture_pane_logic.js';
import { killsSentFor, noteSent, takesPlace } from './batch_highlights.js';
import { matchSplitHighlights } from './split_carry.js';
import { matchRescanHighlights, applyRescanWork } from './rescan_carry.js';
import { applyMatchedWork } from './set_aside_work.js';
import { markBlockCaptured, renameUidsInTakeIndex, streakUid } from './take_index.js';

const hl = (tick, weapon, extra = {}) => ({
  player_index: 3, steam_id: '1', target_player: 'm00cat', start_tick: tick, end_tick: tick + 50,
  kills: [[tick, tick / 100, weapon], [tick + 50, tick / 100 + 0.5, weapon]], victims: ['a', 'b'], ...extra,
});
const block = (i) => ({ take_key: `s/b${i}`, source_streak_indices: [i] });

/** A batch of a ticked highlight and one with no work on it (captured alone,
 *  or unticked since), whose demo `swap(original, takeIndex)` replaces while
 *  it runs: the new highlights and the take index once its report is in. */
function captured(swap) {
  const original = { path: 'C:/two.dem', map_name: 'dod_anzio', tickrate: 100, streaks: [hl(1000, 'K98', { selected: true }), hl(5000, 'BAR'), hl(9000, 'Colt')] };
  const takeIndex = {};
  const dispatches = createDispatches();
  const [ticked, plain] = original.streaks;
  dispatches.add({ sessionId: 's', streaks: [ticked, plain], demoPaths: [original.path, original.path] });
  const now = swap(original, takeIndex);
  const batch = dispatches.of('s');
  [0, 1].forEach((i) => markBlockCaptured(block(i), batch, takeIndex));
  return { original, now, takeIndex, batch };
}
const fresh = (path) => ({ path, map_name: 'dod_anzio', tickrate: 100, splitIndex: 0, streaks: [hl(1000, 'K98'), hl(5000, 'BAR'), hl(9000, 'Colt')] });
const swapFor = (path) => (original, takeIndex) => {
  const piece = fresh(path);
  renameUidsInTakeIndex(takeIndex, applyMatchedWork(original, matchSplitHighlights(original, [piece])));
  return piece;
};

function expectOnTheNewDemo({ original, now, takeIndex, batch }) {
  expect(now.streaks.map((s) => s.status)).toEqual(['Captured', 'Captured', undefined]);
  expect(original.streaks.map((s) => s.status)).toEqual([undefined, undefined, undefined]);
  const uids = now.streaks.slice(0, 2).map((s) => streakUid(now.path, s));
  expect(takeIndex).toEqual({ 's/b0': [uids[0]], 's/b1': [uids[1]] });
  // The untick and Last Batch name the highlights by these.
  expect(batch.streaks).toEqual(now.streaks.slice(0, 2));
  expect(batch.demoPaths).toEqual([now.path, now.path]);
}

describe('a batch whose demo is replaced while it runs (#1735)', () => {
  it('marks the captured highlights on the piece a split put in its place', () => {
    expectOnTheNewDemo(captured(swapFor('C:/two_split1_dod_anzio.dem')));
  });

  it('marks them on the last demo when a repaired copy is split in turn', () => {
    expectOnTheNewDemo(captured((original, takeIndex) => {
      const repaired = swapFor('C:/two_repaired.dem')(original, takeIndex);
      return swapFor('C:/two_repaired_split1.dem')(repaired, takeIndex);
    }));
  });

  it('marks them on the highlights a rescan of the same file made', () => {
    expectOnTheNewDemo(captured((original, takeIndex) => {
      const again = fresh(original.path);
      renameUidsInTakeIndex(takeIndex, applyRescanWork(original, matchRescanHighlights(original, again)));
      return again;
    }));
  });

  describe('with more kills in the highlight that took its place', () => {
    /** `demo` with a kill more at the end of each highlight. */
    const longer = (demo) => {
      demo.streaks.forEach((s) => { s.kills.push([s.end_tick + 40, s.kills[0][1] + 0.9, 'Colt']); s.victims.push('c'); });
      return demo;
    };
    const swapTo = (demo) => (original, takeIndex) => {
      renameUidsInTakeIndex(takeIndex, applyMatchedWork(original, matchSplitHighlights(original, [demo])));
      return demo;
    };
    const ranges = (demo) => demo.streaks.map((s) => [s.start_index, s.end_index]);

    it('gives it the Kill Range the clip has, once it is captured', () => {
      const { now } = captured(swapTo(longer(fresh('C:/two_repaired.dem'))));
      expect(now.streaks.map((s) => s.status)).toEqual(['Captured', 'Captured', undefined]);
      expect(ranges(now)).toEqual([[0, 1], [0, 1], [undefined, undefined]]);
      expect(now.streaks[1].kill_count).toBe(2);
    });

    it('a kill found between the clip\'s own keeps its range and its take\'s', () => {
      const between = (demo) => {
        demo.streaks.forEach((s) => { s.kills.splice(1, 0, [s.start_tick + 20, s.kills[0][1] + 0.2, 'Colt']); s.victims.splice(1, 0, 'c'); });
        return demo;
      };
      const original = fresh('C:/two.dem');
      const dispatches = createDispatches();
      const killRanges = [{ start: 0, end: 1 }, { start: 1, end: 1 }];
      dispatches.add({ sessionId: 's', streaks: original.streaks.slice(0, 2), demoPaths: [original.path, original.path], killRanges });
      const again = between(fresh(original.path));
      applyRescanWork(original, matchRescanHighlights(original, again));
      [0, 1].forEach((i) => markBlockCaptured(block(i), dispatches.of('s'), {}));
      expect(again.streaks.map((s) => s.capturedRange)).toEqual([{ start: 0, end: 2 }, { start: 2, end: 2 }, undefined]);
      expect(ranges(again)[0]).toEqual([0, 2]);
    });

    it('knows the kills it was sent for after a kill is found between them, then one before', () => {
      const [from, between, before] = [hl(1000, 'K98'), hl(1000, 'K98'), hl(1000, 'K98')];
      between.kills.splice(1, 0, [1020, 10.2, 'Colt']);
      before.kills = [[900, 9, 'BAR'], ...between.kills];
      noteSent([from]);
      const piece = { path: 'C:/two.dem' };
      takesPlace({ from, to: between, piece, start_index: 0, end_index: 2, at: [0, 2] });
      expect(killsSentFor(between)).toEqual({ start_index: 0, end_index: 2 });
      // Replaced once more, by one with a kill between the last two.
      const last = { ...hl(1000, 'K98'), kills: [...before.kills.slice(0, 3), [1040, 10.4, 'BAR'], before.kills[3]] };
      takesPlace({ from: between, to: last, piece, start_index: 1, end_index: 4, at: [1, 2, 4] });
      expect(killsSentFor(last)).toEqual({ start_index: 1, end_index: 4 });
      // `at` without one of them: the match's own range.
      const cut = hl(1000, 'K98');
      takesPlace({ from: last, to: cut, piece, start_index: 0, end_index: 1, at: [0] });
      expect(killsSentFor(cut)).toEqual({ start_index: 0, end_index: 1 });
      // Beside a clip of its own, sent too: both clips' kills.
      const both = { ...hl(1000, 'K98'), kills: last.kills, start_index: 0, end_index: 1 };
      noteSent([both]);
      takesPlace({ from: last, to: both, piece, start_index: 3, end_index: 4, at: [3] });
      expect(killsSentFor(both)).toEqual({ start_index: 0, end_index: 4 });
    });

    it('also when that demo is replaced in turn, with more kills before them too', () => {
      const earlier = (demo) => {
        demo.streaks.forEach((s) => { s.kills.unshift([s.start_tick - 40, s.kills[0][1] - 0.4, 'Colt']); s.victims.unshift('d'); });
        return demo;
      };
      const { now } = captured((original, takeIndex) => {
        const repaired = swapTo(earlier(fresh('C:/two_repaired.dem')))(original, takeIndex);
        return swapTo(earlier(earlier(longer(fresh('C:/two_repaired_split1.dem')))))(repaired, takeIndex);
      });
      expect(ranges(now)).toEqual([[2, 3], [2, 3], [undefined, undefined]]);
    });

    it('covers its own clip too when the demo that took the place was in the batch', () => {
      const repaired = longer(fresh('C:/two_repaired.dem'));
      const original = { path: 'C:/two.dem', map_name: 'dod_anzio', tickrate: 100, streaks: [hl(1000, 'K98')] };
      const dispatches = createDispatches();
      dispatches.add({ sessionId: 's', streaks: [original.streaks[0], repaired.streaks[0]], demoPaths: [original.path, repaired.path] });
      swapTo(repaired)(original, {});
      [0, 1].forEach((i) => markBlockCaptured(block(i), dispatches.of('s'), {}));
      expect(ranges(repaired)[0]).toEqual([0, 2]);
    });

    it('is set over a Captured set by hand, and not again once the clip is marked', () => {
      const takeIndex = {};
      const demo = longer(fresh('C:/two_repaired.dem'));
      const { now, batch } = captured((original) => {
        swapTo(demo)(original, takeIndex);
        Object.assign(demo.streaks[1], { status: 'Captured', statusByHand: true });
        return demo;
      });
      expect(ranges(now)[1]).toEqual([0, 1]);
      // Every kill again, by the user, between the clip's mark and the batch's end.
      now.streaks[1].end_index = 2;
      markBlockCaptured(block(1), batch, takeIndex);
      expect(ranges(now)[1]).toEqual([0, 2]);
    });

    it('leaves a range the user has set since, and one whose clip failed', () => {
      const demo = longer(fresh('C:/two_repaired.dem'));
      const { now } = captured((original, takeIndex) => {
        swapTo(demo)(original, takeIndex);
        Object.assign(demo.streaks[1], { start_index: 1, end_index: 2 });
        return demo;
      });
      expect(ranges(now)[1]).toEqual([1, 2]);

      const original = { path: 'C:/two.dem', map_name: 'dod_anzio', tickrate: 100, streaks: [hl(1000, 'K98')] };
      createDispatches().add({ sessionId: 's', streaks: original.streaks, demoPaths: [original.path] });
      const failed = swapTo(longer(fresh('C:/two_repaired.dem')))(original, {});
      expect(ranges(failed)[0]).toEqual([undefined, undefined]);
    });

    it('covers both of two that a repair joined into one life', () => {
      const one = { ...hl(1000, 'K98'), kills: [[1000, 10, 'K98'], [1050, 10.5, 'K98'], [1200, 12, 'BAR'], [1250, 12.5, 'BAR'], [1300, 13, 'Colt']], victims: ['a', 'b', 'a', 'b', 'c'] };
      const original = { path: 'C:/two.dem', map_name: 'dod_anzio', tickrate: 100, streaks: [hl(1000, 'K98'), hl(1200, 'BAR')] };
      const dispatches = createDispatches();
      dispatches.add({ sessionId: 's', streaks: original.streaks, demoPaths: [original.path, original.path] });
      swapTo({ ...fresh('C:/two_repaired.dem'), streaks: [one] })(original, {});
      const marked = markBlockCaptured({ take_key: 's/b0', source_streak_indices: [0, 1] }, dispatches.of('s'), {});
      expect(marked.advanced).toBe(1);
      expect([one.start_index, one.end_index]).toEqual([0, 3]);
    });
  });

  it('leaves a highlight an Undo brought back to itself, for the next batch', () => {
    const [own, copys] = [hl(1000, 'K98'), hl(1000, 'K98')];
    noteSent([own]);
    takesPlace({ from: own, to: copys, piece: { path: 'C:/copy.dem' }, start_index: 0, end_index: 1 });
    const dispatches = createDispatches();
    dispatches.add({ sessionId: 'next', streaks: [own], demoPaths: ['C:/own.dem'] });
    expect(dispatches.of('next').streaks[0]).toBe(own);
    // And back again, with no way round in a circle.
    takesPlace({ from: own, to: copys, piece: { path: 'C:/copy.dem' }, start_index: 0, end_index: 1 });
    takesPlace({ from: copys, to: own, piece: { path: 'C:/own.dem' }, start_index: 0, end_index: 1 });
    expect(dispatches.of('next')).toMatchObject({ demoPaths: ['C:/own.dem'] });
    expect(dispatches.of('next').streaks[0]).toBe(own);
  });
});
