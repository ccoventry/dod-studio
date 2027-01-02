import { describe, it, expect } from 'vitest';
import { matchSplitHighlights, applyCarriedWork, carryReport, hasWork, keepQueuedPieceWork, UNCARRIED_REASON } from './split_carry.js';
import { applyMatchedWork } from './set_aside_work.js';
import { noteSent } from './batch_highlights.js';
import { STRINGS } from './strings.js';
import { renameUidsInTakeIndex, streakUid, recordTake, resolveTake } from './take_index.js';

const hl = (kills, extra = {}) => ({
  player_index: 3,
  target_player: 'm00cat',
  steam_id: '76561197972576011',
  kills,
  victims: kills.map((k) => `shot with ${k[2]}`),
  timeline_string: kills.map((k) => k[2]).join(', '),
  ...extra,
});
const demo = (path, streaks, extra = {}) => ({ path, map_name: 'dod_lennon2', tickrate: 100, streaks, ...extra });
const piece = (path, streaks, splitIndex = 0) => ({ ...demo(path, streaks), splitIndex });

describe('matching a split demo\'s highlights (#217)', () => {
  it('has words for every reason work isn\'t carried, for a split and a repair', () => {
    Object.values(UNCARRIED_REASON).forEach((reason) => {
      expect(STRINGS.MAIN.SPLIT_UNCARRIED_REASON[reason]).toBeTruthy();
      expect(STRINGS.REPAIR.UNCARRIED_REASON[reason]).toBeTruthy();
    });
  });

  it('finds the same kills when the piece restarts the clock', () => {
    const from = hl([[9000, 900, 'K98'], [9300, 903, 'BAR'], [9500, 905.2, 'K98']], { curation: 'Keep', notes: 'nice' });
    const to = hl([[100, 10, 'K98'], [400, 13, 'BAR'], [600, 15.1, 'K98']]);
    const result = matchSplitHighlights(demo('a.dem', [from]), [piece('a_map.dem', [to])]);
    expect(result.withWork).toBe(1);
    expect(result.carried).toHaveLength(1);
    expect(result.carried[0]).toMatchObject({ from, to, start_index: 0, end_index: 2, narrowed: false });
  });

  it('ignores highlights with no work on them', () => {
    const result = matchSplitHighlights(demo('a.dem', [hl([[1, 1, 'K98']])]), [piece('p.dem', [hl([[1, 1, 'K98']])])]);
    expect(result).toMatchObject({ carried: [], joined: [], uncarried: [], setAside: [], withWork: 0 });
  });

  it('keeps what a piece lacks with the first map\'s piece, and nothing when there is none (#1972)', () => {
    const [own, aside] = [hl([[1, 1, 'K98']], { notes: 'own' }), hl([[500, 50, 'BAR']], { notes: 'aside' })];
    const original = { ...demo('a.dem', [own]), setAside: [aside] };
    const kept = matchSplitHighlights(original, [piece('p2.dem', [], 1), piece('p1.dem', [])]);
    expect(kept.holder.path).toBe('p1.dem');
    expect(kept.setAside).toEqual([own, aside]);
    // The one set aside before too: it is with another demo now.
    expect(kept.uncarried.map((u) => u.from)).toEqual([own, aside]);
    expect(carryReport(original, kept, ['p1.dem', 'p2.dem']).toast.text).toContain('on 0 of 2 highlights. The other 2 couldn\'t be matched in the split demos: their marks and notes stay with p1.dem');

    const none = matchSplitHighlights(original, [piece('p2.dem', [], 1)]);
    expect(none.holder).toBeNull();
    expect(none.setAside).toEqual([]);
    expect(none.uncarried.map((u) => u.from)).toEqual([own, aside]);
    expect(carryReport(original, none, ['p2.dem']).log.filter((l) => l.includes('NOT KEPT'))).toHaveLength(2);
  });

  it('follows a life the piece split into two highlights, by kills not index', () => {
    const kills = [[100, 10, 'K98'], [200, 12, 'K98'], [900, 40, 'BAR'], [1000, 42, 'Colt']];
    const from = hl(kills, { start_index: 2, end_index: 3, status: 'Pending' });
    const first = hl(kills.slice(0, 2));
    const second = hl(kills.slice(2));
    const result = matchSplitHighlights(demo('a.dem', [from]), [piece('p.dem', [first, second])]);
    expect(result.carried[0]).toMatchObject({ to: second, start_index: 0, end_index: 1, narrowed: false });
  });

  it('keeps a range across two piece highlights on the one with most of its kills, and says so', () => {
    const kills = [[100, 10, 'K98'], [200, 12, 'K98'], [900, 40, 'BAR'], [1000, 42, 'Colt']];
    const from = hl(kills, { start_index: 1, end_index: 3, notes: 'x' });
    const first = hl(kills.slice(0, 2));
    const second = hl(kills.slice(2));
    const result = matchSplitHighlights(demo('a.dem', [from]), [piece('p.dem', [first, second])]);
    expect(result.carried[0]).toMatchObject({ to: second, start_index: 0, end_index: 1, narrowed: true });
  });

  it('tells two players with the same kill pattern apart', () => {
    const kills = [[100, 10, 'K98'], [300, 12, 'K98']];
    const a = hl(kills, { curation: 'Keep' });
    const b = hl(kills, { steam_id: '765611980000', target_player: 'other', player_index: 4, curation: 'Skip' });
    const pa = hl(kills);
    const pb = hl(kills, { steam_id: '765611980000', target_player: 'other', player_index: 4 });
    const result = matchSplitHighlights(demo('a.dem', [a, b]), [piece('p.dem', [pb, pa])]);
    expect(result.carried.map((c) => [c.from, c.to])).toEqual([[a, pa], [b, pb]]);
  });

  it('reports kills it cannot find', () => {
    const from = hl([[100, 10, 'K98'], [200, 12, 'K98']], { notes: 'gone' });
    const other = hl([[100, 10, 'K98'], [200, 12, 'Garand']]);
    const result = matchSplitHighlights(demo('a.dem', [from]), [piece('p.dem', [other])]);
    expect(result.uncarried).toEqual([{ from, reason: UNCARRIED_REASON.NOT_FOUND }]);
  });

  it('a different victim is a different kill', () => {
    const from = hl([[100, 10, 'K98']], { notes: 'n' });
    const other = hl([[100, 10, 'K98']], { victims: ['someone else'] });
    expect(matchSplitHighlights(demo('a.dem', [from]), [piece('p.dem', [other])]).uncarried[0].reason)
      .toBe(UNCARRIED_REASON.NOT_FOUND);
  });

  it('does not guess between two places a single kill fits', () => {
    const from = hl([[100, 10, 'K98']], { victims: [], curation: 'Maybe' });
    const p = piece('p.dem', [hl([[50, 5, 'K98']], { victims: [] }), hl([[500, 50, 'K98']], { victims: [] })]);
    expect(matchSplitHighlights(demo('a.dem', [from]), [p]).uncarried[0].reason).toBe(UNCARRIED_REASON.AMBIGUOUS);
  });

  it('settles a single kill by the piece\'s time offset from the other highlights', () => {
    const anchor = hl([[1000, 100, 'BAR'], [1100, 101, 'BAR']], { victims: [] });
    const from = hl([[3000, 300, 'K98']], { victims: [], curation: 'Keep' });
    const p = piece('p.dem', [
      hl([[100, 10, 'BAR'], [200, 11, 'BAR']], { victims: [] }),
      hl([[1000, 100, 'K98']], { victims: [] }),
      hl([[2100, 210, 'K98']], { victims: [] }),
    ]);
    const result = matchSplitHighlights(demo('a.dem', [anchor, from]), [p]);
    expect(result.carried).toHaveLength(1);
    expect(result.carried[0].to.kills[0][0]).toBe(2100);
  });

  it('only looks in the first map\'s piece', () => {
    const from = hl([[100, 10, 'K98']], { notes: 'n' });
    const result = matchSplitHighlights(demo('a.dem', [from]), [piece('b.dem', [hl([[100, 10, 'K98']])], 1)]);
    expect(result.uncarried[0].reason).toBe(UNCARRIED_REASON.NO_PIECE);
  });

  it('puts two highlights\' work on one piece highlight only once', () => {
    const one = hl([[100, 10, 'K98']], { notes: 'first', victims: [] });
    const two = hl([[100, 10, 'K98']], { notes: 'second', victims: [] });
    const result = matchSplitHighlights(demo('a.dem', [one, two]), [piece('p.dem', [hl([[100, 10, 'K98']], { victims: [] })])]);
    expect(result.carried).toHaveLength(1);
    expect(result.uncarried).toEqual([{ from: two, reason: UNCARRIED_REASON.TAKEN }]);
  });
});

describe('a life the new file is read with more kills in', () => {
  const kills = [[1000, 10, 'K98'], [1200, 12, 'BAR'], [1500, 15, 'K98']];
  const from = hl([kills[0], kills[2]], { curation: 'Keep', start_index: 0, end_index: 1 });
  const lookalike = hl([[9000, 90, 'K98'], [9500, 95, 'K98']]);
  const match = (streaks) => matchSplitHighlights(demo('D:/whole.dem', [from]), [piece('D:/whole_split1.dem', streaks)]);

  it('keeps its work, also with another life that looks like the old one', () => {
    const to = hl(kills);
    [[to], [to, lookalike]].forEach((streaks) => {
      expect(match(streaks)).toMatchObject({ carried: [{ from, to, start_index: 0, end_index: 2 }], setAside: [] });
    });
  });

  it('is found by the times where Repair moved the ticks, on a clock that runs', () => {
    const moved = hl(kills.map(([tick, secs, weapon]) => [tick + 300, secs, weapon]));
    expect(match([moved, lookalike]).carried.map((c) => c.to)).toEqual([moved]);
    // So is work set aside with the demo, and a highlight a batch was sent with.
    const sent = hl(from.kills);
    noteSent([sent]);
    const result = matchSplitHighlights({ ...demo('D:/whole.dem', [sent]), setAside: [from] }, [piece('D:/whole_repaired.dem', [moved])]);
    expect([result.carried, result.pick].map((l) => l.map((c) => [c.from, c.to]))).toEqual([[[from, moved]], [[sent, moved]]]);
    const stuck = (s) => hl(s.kills.map(([tick, , weapon]) => [tick + 300, 10, weapon]));
    const old = hl([[1000, 10, 'K98'], [1500, 10, 'K98']], { curation: 'Keep' });
    expect(matchSplitHighlights(demo('D:/whole.dem', [old]), [piece('D:/whole_repaired.dem', [stuck(moved)])]).carried).toEqual([]);
  });
});

describe('putting the work back', () => {
  it('copies what the user set and the mapped range, and renames the take', () => {
    const kills = [[100, 10, 'K98'], [200, 12, 'K98'], [900, 40, 'BAR'], [1000, 42, 'Colt']];
    const from = hl(kills, {
      start_index: 2, end_index: 3, status: 'Captured', statusByHand: true, selected: true,
      notes: 'n', clipName: 'clip', curation: 'Keep',
    });
    const second = hl(kills.slice(2));
    const original = demo('C:/d/a.dem', [from]);
    const p = piece('C:/d/a_dod_lennon2.dem', [hl(kills.slice(0, 2)), second]);
    const takeIndex = {};
    recordTake(takeIndex, 'sess/chain_01_b0', [streakUid(original.path, from), 'C:/d/other.dem#1#5#5']);

    const result = matchSplitHighlights(original, [p]);
    const renames = applyCarriedWork(original, result.carried);
    renameUidsInTakeIndex(takeIndex, renames);

    expect(second).toMatchObject({
      status: 'Captured', statusByHand: true, selected: true, notes: 'n', clipName: 'clip',
      curation: 'Keep', start_index: 0, end_index: 1,
    });
    expect(resolveTake(takeIndex, 'sess/chain_01_b0')).toEqual([streakUid(p.path, second), 'C:/d/other.dem#1#5#5']);
  });

  it('hasWork counts what a split or a rescan carries', () => {
    expect(hasWork(hl([[1, 1, 'K98']]))).toBe(false);
    expect(hasWork(hl([[1, 1, 'K98']], { status: 'None' }))).toBe(false);
    expect(hasWork(hl([[1, 1, 'K98']], { selected: true }))).toBe(true);
    expect(hasWork(hl([[1, 1, 'K98'], [2, 2, 'K98']], { end_index: 0 }))).toBe(true);
  });
});

describe('the split\'s report', () => {
  it('counts carried and not carried, and logs every one left behind with its work', () => {
    const kept = hl([[100, 10, 'K98']], { curation: 'Keep', viewdemo_times: [70] });
    const lost = hl([[5000, 500, 'Garand'], [5100, 501, 'Garand']], {
      curation: 'Skip', notes: 'too far', status: 'Rendered', viewdemo_times: [125, 126],
    });
    const original = demo('C:/d/a.dem', [kept, lost]);
    const result = matchSplitHighlights(original, [piece('C:/d/a_x.dem', [hl([[100, 10, 'K98']])])]);
    const report = carryReport(original, result, ['C:/d/a_x.dem']);
    expect(report.toast.type).toBe('warning');
    expect(report.toast.text).toContain('1 of 2');
    expect(report.log[0]).toContain('kept the work on 1 of 2');
    expect(report.log).toHaveLength(2);
    expect(report.log[1]).toContain('2:05');
    expect(report.log[1]).toContain('m00cat');
    expect(report.log[1]).toContain('Review: Skip');
    expect(report.log[1]).toContain('Status: Rendered');
    expect(report.log[1]).toContain('Note: "too far"');
  });

  it('says nothing when nothing had work on it', () => {
    const original = demo('a.dem', [hl([[1, 1, 'K98']])]);
    expect(carryReport(original, matchSplitHighlights(original, []), [])).toEqual({ toast: null, log: [] });
  });

  it('a clean carry is a success', () => {
    const from = hl([[100, 10, 'K98']], { notes: 'n' });
    const original = demo('a.dem', [from]);
    const report = carryReport(original, matchSplitHighlights(original, [piece('p.dem', [hl([[100, 10, 'K98']])])]), ['p.dem']);
    expect(report.toast.type).toBe('success');
    expect(report.toast.text).toContain('the 1 highlight with work on it');
  });
});

describe('a piece already in the queue keeps its own work (#2368)', () => {
  const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
  const later = [[9900, 99, 'Colt']];

  it('joins onto its highlights with work of their own, and carries onto the rest', () => {
    const original = demo('a.dem', [hl(kills, { curation: 'Skip', clipName: 'old' }), hl(later, { notes: 'n' })]);
    const own = hl(kills, { curation: 'Keep' });
    const bare = hl(later);
    const queued = piece('a_split1_lennon2.dem', [own, bare]);
    const result = keepQueuedPieceWork(matchSplitHighlights(original, [queued]), ['A_split1_lennon2.dem']);
    expect(result.carried.map((c) => c.to)).toEqual([bare]);
    expect(result.joined.map((j) => [j.to, j.queued])).toEqual([[own, true]]);
    applyMatchedWork(original, result);
    expect(own).toMatchObject({ curation: 'Keep', clipName: 'old' });
    expect(bare.notes).toBe('n');
    const report = carryReport(original, result, [queued.path]);
    expect(report.log).toContainEqual(expect.stringContaining('a_split1_lennon2.dem was already in the queue and kept its own Review mark'));
    expect(report.toast).toMatchObject({ type: 'warning' });
    expect(report.toast.text).toContain('On 1 highlight a piece already in the queue kept its own work');
    expect(report.toast.text).not.toContain('set aside earlier');
  });

  it("logs that the clip has other kills than the piece's narrower Kill Range, both being Captured", () => {
    const original = demo('a.dem', [hl(kills, { status: 'Captured' })]);
    const own = hl(kills, { status: 'Captured', start_index: 1, end_index: 1 });
    const queued = piece('p.dem', [own]);
    const result = keepQueuedPieceWork(matchSplitHighlights(original, [queued]), ['p.dem']);
    applyMatchedWork(original, result);
    expect([own.start_index, own.end_index]).toEqual([1, 1]);
    expect(carryReport(original, result, [queued.path]).log)
      .toContainEqual(expect.stringMatching(/the clip captured on the split demo has kills 1-2, not the Kill Range p\.dem kept/));
  });

  it("logs the same of the piece's own clip when the split demo's work was chosen", () => {
    const original = demo('a.dem', [hl(kills, { status: 'Captured', start_index: 1, end_index: 1 })]);
    const own = hl(kills, { status: 'Captured' });
    const queued = piece('p.dem', [own]);
    const result = keepQueuedPieceWork(matchSplitHighlights(original, [queued]), ['p.dem']);
    applyMatchedWork(original, result, { originalWins: true });
    expect([own.start_index, own.end_index]).toEqual([1, 1]);
    expect(carryReport(original, result, [queued.path]).log)
      .toContainEqual(expect.stringMatching(/the clip captured in p\.dem has kills 1-2, not the Kill Range of the split demo it has now/));
  });

  it('says that a Kill Range over two of its highlights went on with one, unless that one kept its own (part of #2273)', () => {
    const over = [...kills, ...later];
    const logOf = (own) => {
      const original = demo('a.dem', [hl(over, { start_index: 1, end_index: 2, notes: 'n' })]);
      const queued = piece('p.dem', [hl(kills, { notes: 'mine', ...own }), hl(later)]);
      const result = keepQueuedPieceWork(matchSplitHighlights(original, [queued]), ['p.dem']);
      applyMatchedWork(original, result);
      expect(result.joined).toHaveLength(1);
      return carryReport(original, result, [queued.path]).log.join('\n');
    };
    expect(logOf({})).toContain('its Kill Range spans two highlights in p.dem');
    const kept = logOf({ start_index: 0, end_index: 0 });
    expect(kept).toContain('kept its own Kill Range');
    expect(kept).not.toContain('spans two highlights');
  });

  // The original's own work is newer than what a rescan set aside with it, so
  // it fills in first, as on a piece that wasn't queued.
  it("fills in from the original's own work before the work set aside earlier", () => {
    const original = {
      ...demo('a.dem', [hl(kills, { curation: 'Keep', notes: 'newer' })]),
      setAside: [hl(kills, { curation: 'Skip', notes: 'older' })],
    };
    const onto = (extra, queuedPaths) => {
      const to = hl(kills, extra);
      applyMatchedWork(original, keepQueuedPieceWork(matchSplitHighlights(original, [piece('p.dem', [to])]), queuedPaths));
      return [to.curation, to.notes];
    };
    expect(onto({ notes: 'mine' }, ['p.dem'])).toEqual(['Keep', 'mine / newer / older']);
    expect(onto({}, [])).toEqual(['Keep', 'newer / older']);
  });

  it('leaves the work of a piece that was not queued to be carried as before', () => {
    const original = demo('a.dem', [hl(kills, { curation: 'Skip' })]);
    const scanned = hl(kills, { curation: 'Keep' });
    const result = keepQueuedPieceWork(matchSplitHighlights(original, [piece('p.dem', [scanned])]), ['other.dem']);
    expect(result.carried.map((c) => c.to)).toEqual([scanned]);
    expect(result.joined).toEqual([]);
  });
});
