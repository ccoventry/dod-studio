import { describe, it, expect } from 'vitest';
import { WORK, movedUids, moveWork, moveWorkOverSaved } from './covered_demo_work.js';
import { streakUid } from './take_index.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const moved = (from, to, at = 0) => {
  const [a, b] = [highlightOf(1, from), highlightOf(1, to)];
  return { to: b, ...moveWork(a, b, at) };
};

describe('moveWork', () => {
  it('moves everything onto a highlight with no work', () => {
    const work = { curation: 'Keep', notes: 'nice', start_index: 1, end_index: 2, selected: true, clipName: 'opener', status: 'Captured' };
    const result = moved(work, {});
    expect(result.to).toMatchObject(work);
    expect(result.behind).toEqual([]);
    expect(result.moved.sort()).toEqual([WORK.MARK, WORK.NOTE, WORK.RANGE, WORK.CLIP_NAME, WORK.STATUS, WORK.TICK].sort());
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
    expect(moved({ curation: 'Keep', notes: 'x', start_index: 1 }, { curation: 'Keep', notes: 'x', start_index: 1 }))
      .toMatchObject({ moved: [], behind: [] });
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

  it('a captured highlight cut short brings its kills as the Kill Range', () => {
    const cut = (extra) => { const s = highlightOf(1); return { ...s, kills: s.kills.slice(1), victims: s.victims.slice(1), kill_count: 2, end_index: 1, ...extra }; };
    for (const status of ['Captured', 'Rendered']) {
      const to = highlightOf(1);
      expect(moveWork(cut({ status }), to, 1)).toMatchObject({ moved: [WORK.RANGE, WORK.STATUS], behind: [] });
      expect(to).toMatchObject({ status, start_index: 1, end_index: 2 });
    }
    // Not captured: nothing was cut on purpose. A clip of its own: that has every kill.
    for (const [from, own] of [[{ curation: 'Keep' }, {}], [{ status: 'Captured' }, { status: 'Rendered' }]]) {
      const to = highlightOf(1, own);
      moveWork(cut(from), to, 1);
      expect(to).toMatchObject({ start_index: 0, end_index: 2 });
    }
  });

  it('a Skip never unticks a highlight picked by hand, and a tick never lands on a Skip', () => {
    const skip = moved({ curation: 'Skip' }, { selected: true });
    expect(skip.to.selected).toBe(true);
    expect(skip.to.curation).toBeUndefined();
    expect(skip).toMatchObject({ moved: [], behind: [WORK.SKIP] });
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

describe('moveWorkOverSaved', () => {
  const over = (from, saved) => {
    const to = highlightOf(1, saved);
    return { to, ...moveWorkOverSaved(highlightOf(1, from), to, 0) };
  };

  it('the project\'s work wins over marks just brought in, and says what gave way', () => {
    const { to, gaveWay, behind } = over({ curation: 'Skip', notes: 'new', start_index: 1 }, { curation: 'Keep', notes: 'old', end_index: 1 });
    expect(to).toMatchObject({ curation: 'Skip', notes: 'new', start_index: 1, end_index: 2 });
    expect(behind).toEqual([]);
    expect(gaveWay).toMatchObject({ parts: [WORK.MARK, WORK.RANGE, WORK.NOTE], saved: { curation: 'Keep', notes: 'old', end_index: 1 } });
  });

  it('what the project left empty keeps the saved value', () => {
    const { to, gaveWay } = over({ clipName: 'opener' }, { curation: 'Keep', notes: 'old', end_index: 1 });
    expect(to).toMatchObject({ clipName: 'opener', curation: 'Keep', notes: 'old', start_index: 0, end_index: 1 });
    expect(gaveWay).toBeNull();
    expect(over({ curation: 'Keep', notes: 'a' }, { curation: 'Keep', notes: 'a' }).gaveWay).toBeNull();
  });

  it('a tick in the project wins over a saved Skip', () => {
    const { to, gaveWay } = over({ selected: true }, { curation: 'Skip' });
    expect(to.selected).toBe(true);
    expect(to.curation).toBeUndefined();
    expect(gaveWay.parts).toEqual([WORK.SKIP]);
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
