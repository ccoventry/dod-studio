import { describe, it, expect } from 'vitest';
import { createDispatches } from './capture_pane_logic.js';
import { noteSent, takesPlace } from './batch_highlights.js';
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

  it('keeps the kills the batch records when the highlight in its place has more', () => {
    const { now } = captured((original, takeIndex) => {
      const repaired = fresh('C:/two_repaired.dem');
      repaired.streaks.forEach((s) => { s.kills.push([s.end_tick + 40, s.kills[0][1] + 0.9, 'Colt']); s.victims.push('c'); });
      renameUidsInTakeIndex(takeIndex, applyMatchedWork(original, matchSplitHighlights(original, [repaired])));
      return repaired;
    });
    expect(now.streaks.map((s) => [s.status, s.start_index, s.end_index])).toEqual([['Captured', 0, 1], ['Captured', 0, 1], [undefined, undefined, undefined]]);
  });

  it('leaves a highlight an Undo brought back to itself, for the next batch', () => {
    const [own, copys] = [hl(1000, 'K98'), hl(1000, 'K98')];
    noteSent([own]);
    takesPlace(own, copys, 'C:/copy.dem');
    const dispatches = createDispatches();
    dispatches.add({ sessionId: 'next', streaks: [own], demoPaths: ['C:/own.dem'] });
    expect(dispatches.of('next').streaks[0]).toBe(own);
    // And back again, with no way round in a circle.
    takesPlace(own, copys, 'C:/copy.dem');
    takesPlace(copys, own, 'C:/own.dem');
    expect(dispatches.of('next')).toMatchObject({ demoPaths: ['C:/own.dem'] });
    expect(dispatches.of('next').streaks[0]).toBe(own);
  });
});
