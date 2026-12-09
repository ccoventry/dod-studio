import { describe, it, expect } from 'vitest';
import { WORK, movedUids, moveWork } from './covered_demo_work.js';
import { streakUid } from './take_index.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const moved = (from, to, at = 0) => {
  const [a, b] = [highlightOf(1, from), highlightOf(1, to)];
  const behind = moveWork(a, b, at);
  return { to: b, behind };
};

describe('moveWork', () => {
  it('moves everything onto a highlight with no work', () => {
    const work = { curation: 'Keep', notes: 'nice', start_index: 1, end_index: 2, selected: true, clipName: 'opener', status: 'Captured' };
    const { to, behind } = moved(work, {});
    expect(to).toMatchObject(work);
    expect(behind).toEqual([]);
  });

  it('keeps the staying copy\'s mark, joins the notes, and says what stayed behind', () => {
    const { to, behind } = moved(
      { curation: 'Keep', notes: 'mine', clipName: 'a', status: 'Captured', start_index: 1 },
      { curation: 'Maybe', notes: 'theirs', clipName: 'b', status: 'Rendered', end_index: 1 },
    );
    expect(to).toMatchObject({ curation: 'Maybe', notes: 'theirs / mine', clipName: 'b', status: 'Rendered', start_index: 0, end_index: 1 });
    expect(behind).toEqual([WORK.MARK, WORK.RANGE, WORK.CLIP_NAME, WORK.STATUS]);
  });

  it('changes nothing for a highlight with no work, and reports nothing when both agree', () => {
    const before = highlightOf(1, { curation: 'Keep', notes: 'x' });
    expect(moved({}, { curation: 'Keep', notes: 'x' }).to).toEqual(before);
    expect(moved({ curation: 'Keep', notes: 'x', start_index: 1 }, { curation: 'Keep', notes: 'x', start_index: 1 }).behind).toEqual([]);
  });

  it('puts the Kill Range on the same kills of a longer highlight', () => {
    const from = highlightOf(1, { start_index: 1, end_index: 2 });
    const to = { ...highlightOf(1), kills: [[1, 1, 'BAR'], [2, 2, 'BAR'], ...highlightOf(1).kills], start_index: 0, end_index: 4 };
    moveWork(from, to, 2);
    expect(to).toMatchObject({ start_index: 3, end_index: 4 });
  });

  it('leaves the Kill Range a captured highlight was captured with', () => {
    const { to, behind } = moved({ start_index: 1 }, { status: 'Captured' });
    expect(to).toMatchObject({ start_index: 0, end_index: 2 });
    expect(behind).toEqual([WORK.RANGE]);
  });

  it('a Skip never unticks a highlight picked by hand, and a tick never lands on a Skip', () => {
    const skip = moved({ curation: 'Skip' }, { selected: true });
    expect(skip.to.selected).toBe(true);
    expect(skip.to.curation).toBeUndefined();
    expect(skip.behind).toEqual([WORK.MARK]);
    const tick = moved({ selected: true }, { curation: 'Skip' });
    expect(tick.to.selected).toBe(false);
    expect(tick.behind).toEqual([WORK.TICK]);
  });

  it('a status set by hand stays by hand, None included', () => {
    expect(moved({ status: 'Rendered', statusByHand: true }, {}).to).toMatchObject({ status: 'Rendered', statusByHand: true });
    expect(moved({ status: 'Captured' }, { status: 'None', statusByHand: true }).to.status).toBe('None');
  });

  it('two copies with one note leave it once', () => {
    const to = highlightOf(1);
    moveWork(highlightOf(1, { notes: 'a' }), to, 0);
    moveWork(highlightOf(1, { notes: 'b' }), to, 0);
    moveWork(highlightOf(1, { notes: 'a' }), to, 0);
    expect(to.notes).toBe('a / b');
  });
});

describe('movedUids', () => {
  it('maps every highlight\'s id, worked on or not, to the staying copy\'s', () => {
    const [gone, keeper] = [demoOf('gone', [1, 2]), demoOf('keeper', [1, 2])];
    const moves = gone.streaks.map((from, i) => ({ from, to: keeper.streaks[i], keeper, at: 0 }));
    expect([...movedUids(gone, moves)]).toEqual([0, 1].map((i) => [
      streakUid(gone.path, gone.streaks[i]), streakUid(keeper.path, keeper.streaks[i])]));
  });
});
