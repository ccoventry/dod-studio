import { describe, it, expect } from 'vitest';
import { matchRescanHighlights, matchSetAside, applyRescanWork, rescanReport } from './rescan_carry.js';
import { keepSetAside } from './set_aside.js';
import { noteSent } from './batch_highlights.js';
import { UNCARRIED_REASON } from './split_carry.js';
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
const PATH = 'C:/demos/a.dem';
const demo = (streaks) => ({ path: PATH, map_name: 'dod_anzio', tickrate: 100, streaks });

describe('carrying work across a rescan', () => {
  it('keeps the work on a highlight whose uid is unchanged, range as it was', () => {
    const kills = [[100, 1, 'K98'], [200, 3, 'K98'], [300, 5, 'BAR']];
    const from = hl(kills, { notes: 'n', curation: 'Keep', start_index: 1, end_index: 2 });
    const to = hl(kills);
    const result = matchRescanHighlights(demo([from]), demo([to]));
    expect(result.carried).toEqual([expect.objectContaining({ from, to, exact: true, start_index: 1, end_index: 2 })]);
    expect(applyRescanWork(demo([from]), result).size).toBe(0);
    expect(to).toMatchObject({ notes: 'n', curation: 'Keep', start_index: 1, end_index: 2 });
  });

  it('a life split in two: work on kills 2-4 moves to the 3-kill highlight, range remapped', () => {
    // Older detection: one 4-kill life opening with a grenade. Newer: the
    // grenade kill is its own highlight, so neither new uid is the old one.
    const kills = [[100, 10, 'Grenade'], [400, 13, 'K98'], [600, 15, 'K98'], [800, 17.5, 'BAR']];
    const from = hl(kills, { start_index: 1, end_index: 3, notes: 'the triple', curation: 'Keep', status: 'Captured' });
    const nade = hl(kills.slice(0, 1));
    const triple = hl(kills.slice(1));
    const previous = demo([from]);
    const fresh = demo([nade, triple]);
    const takeIndex = {};
    recordTake(takeIndex, 'sess/chain_01_b0', [streakUid(PATH, from)]);

    const result = matchRescanHighlights(previous, fresh);
    expect(result.uncarried).toEqual([]);
    expect(result.carried).toEqual([expect.objectContaining({ from, to: triple, start_index: 0, end_index: 2, narrowed: false })]);
    expect(result.carried[0].exact).toBeUndefined();
    renameUidsInTakeIndex(takeIndex, applyRescanWork(previous, result));
    expect(triple).toMatchObject({ notes: 'the triple', curation: 'Keep', status: 'Captured', start_index: 0, end_index: 2 });
    expect(nade.notes).toBeUndefined();
    expect(resolveTake(takeIndex, 'sess/chain_01_b0')).toEqual([streakUid(PATH, triple)]);
  });

  it('a life that gained a kill in its middle keeps the work, its range and its take', () => {
    const kills = [[100, 10, 'K98'], [400, 13, 'K98'], [600, 15, 'K98'], [800, 17.5, 'BAR']];
    const older = [kills[0], kills[2], kills[3]];
    const carry = (work) => {
      const [previous, fresh] = [demo([hl(older, work)]), demo([hl(kills), hl([[5000, 60, 'BAR']])])];
      const result = matchRescanHighlights(previous, fresh);
      expect(result.setAside).toEqual([]);
      applyRescanWork(previous, result);
      return fresh.streaks[0];
    };
    expect(carry({ notes: 'n', curation: 'Keep' })).toMatchObject({ notes: 'n', curation: 'Keep', start_index: 0, end_index: 3 });
    expect(carry({ curation: 'Keep', start_index: 1, end_index: 2 })).toMatchObject({ start_index: 2, end_index: 3 });
    expect(carry({ status: 'Captured', start_index: 0, end_index: 1, capturedRange: { start: 0, end: 1 } }))
      .toMatchObject({ status: 'Captured', start_index: 0, end_index: 2, capturedRange: { start: 0, end: 2 } });
  });

  it('a life that gained a kill takes its work although a victim is named another way now', () => {
    const kills = [[100, 10, 'K98'], [400, 13, 'K98'], [600, 15, 'K98']];
    const from = hl([kills[0], kills[2]], { victims: ['Player 40', 'Bob'], notes: 'n' });
    const to = hl(kills, { victims: ['Andr\u{fffd}', 'Carl', 'Bob'] });
    expect(matchRescanHighlights(demo([from]), demo([to])).carried).toEqual([expect.objectContaining({ from, to })]);
  });

  it('a grenade that killed two keeps the Kill Range and the take on the victim they were made for', () => {
    const both = [[1000, 10, 'Grenade'], [1000, 10, 'Grenade']];
    const carry = (from, to) => {
      const [previous, fresh] = [demo([from]), demo([to])];
      applyRescanWork(previous, matchRescanHighlights(previous, fresh));
      return fresh.streaks[0];
    };
    const captured = { status: 'Captured', start_index: 0, end_index: 0, capturedRange: { start: 0, end: 0 } };
    expect(carry(hl(both.slice(1), { victims: ['Bob'], ...captured }), hl(both, { victims: ['Andr\u{fffd}', 'Bob'] })))
      .toMatchObject({ status: 'Captured', start_index: 1, end_index: 1, capturedRange: { start: 1, end: 1 } });
    // A later kill makes it a life with one between: the same.
    const last = [1500, 15, 'K98'];
    const older = hl([both[1], [1200, 12, 'BAR'], last], { victims: ['Bob', 'Carl', 'Dan'], ...captured, end_index: 1, capturedRange: { start: 0, end: 1 } });
    expect(carry(older, hl([...both, [1200, 12, 'BAR'], [1300, 13, 'BAR'], last], { victims: ['Andr\u{fffd}', 'Bob', 'Carl', 'Ed', 'Dan'] })))
      .toMatchObject({ start_index: 1, end_index: 2, capturedRange: { start: 1, end: 2 } });
    // Both known before, one of them by another name.
    expect(carry(hl([...both, last], { victims: ['Player 40', 'Bob', 'Dan'], start_index: 0, end_index: 1 }), hl([...both, [1200, 12, 'BAR'], last], { victims: ['Andr\u{fffd}', 'Bob', 'Carl', 'Dan'] })))
      .toMatchObject({ start_index: 0, end_index: 1 });
  });

  it('a life that gained a kill is only found as the same player\'s, in one place, and once', () => {
    const kills = [[100, 10, 'K98'], [400, 13, 'K98'], [600, 15, 'K98']];
    const from = hl([kills[0], kills[2]], { notes: 'n' });
    const reasonFor = (...fresh) => matchRescanHighlights(demo([from]), demo(fresh)).uncarried.map((u) => u.reason);
    expect(reasonFor(hl(kills, { player_index: 4, steam_id: '2' }))).toEqual([UNCARRIED_REASON.NOT_FOUND]);
    expect(reasonFor(hl(kills), hl(kills))).toEqual([UNCARRIED_REASON.NOT_FOUND]);

    // Two highlights that are one life now: the last one's work finds it taken.
    const one = [kills[0], [400, 13, 'BAR'], kills[2]];
    const middle = hl([one[1]], { curation: 'Keep' });
    const result = matchRescanHighlights(demo([from, middle]), demo([hl(one)]));
    expect(result.carried.map((c) => c.from)).toEqual([from]);
    expect(result.uncarried).toEqual([{ from: middle, reason: UNCARRIED_REASON.TAKEN }]);
    // And so does one whose kills lie apart in a life that kept its id.
    const whole = hl(one, { curation: 'Skip' });
    const kept = matchRescanHighlights(demo([whole, hl([one[0], one[2]], { player_index: 3, notes: 'n' })]), demo([hl(one), hl([[5000, 50, 'K98'], [5200, 55, 'K98']])]));
    expect(kept.carried.map((c) => c.from)).toEqual([whole]);
    expect(kept.uncarried.map((u) => u.reason)).toEqual([UNCARRIED_REASON.TAKEN]);
  });

  it('a life that gained a kill keeps its work though one other life looks like the old one', () => {
    const KEY = '100-old';
    const gained = hl([[1000, 10, 'K98'], [1200, 12, 'BAR'], [1300, 13, 'K98']], { victims: ['x', 'z', 'y'] });
    const lookalike = hl([[5000, 50, 'K98'], [5300, 53, 'K98']], { victims: ['x', 'y'] });
    // Known to be the same file, another file, and work from before keys were kept.
    [[KEY, KEY], [KEY, '200-new'], [undefined, undefined]].forEach(([made, now]) => {
      const from = hl([[1000, 10, 'K98'], [1300, 13, 'K98']], { victims: ['x', 'y'], curation: 'Keep', source_key: made });
      const result = matchRescanHighlights({ ...demo([from]), file_key: made }, { ...demo([gained, lookalike]), file_key: now });
      expect(result.carried).toEqual([expect.objectContaining({ from, to: gained, start_index: 0, end_index: 2 })]);
    });
    // A lone kill whose victim has another name now, in a life that gained one after it.
    const lone = hl([[1000, 10, 'K98']], { victims: ['Player 40'], notes: 'n', source_key: KEY });
    const longer = hl([[1000, 10, 'K98'], [1200, 12, 'BAR']], { victims: ['Andr\u{fffd}', 'z'] });
    const unnamed = hl([[9000, 90, 'K98']], { victims: [undefined] });
    expect(matchRescanHighlights({ ...demo([lone]), file_key: KEY }, { ...demo([longer, unnamed]), file_key: KEY }).carried)
      .toEqual([expect.objectContaining({ from: lone, to: longer, start_index: 0, end_index: 0 })]);
    // Set aside with the demo, it comes back to its own life too.
    const aside = hl([[1000, 10, 'K98'], [1300, 13, 'K98']], { victims: ['x', 'y'], curation: 'Keep', source_key: KEY });
    expect(matchRescanHighlights({ ...demo([]), setAside: [aside] }, { ...demo([gained, lookalike]), file_key: KEY }).carried.map((c) => c.to)).toEqual([gained]);
  });

  it('a one-kill highlight that fits two places goes to the one with its kill at its own tick', () => {
    const from = hl([[600, 15, 'K98']], { notes: 'n' });
    const [gained, other] = [hl([[400, 13, 'BAR'], [600, 15, 'K98']]), hl([[9000, 99, 'K98']])];
    expect(matchRescanHighlights(demo([from]), demo([gained, other])).carried).toEqual([expect.objectContaining({ from, to: gained, start_index: 1, end_index: 1 })]);
  });

  it('a take whose kills aren\'t all the highlight\'s has no range on the life that gained one', () => {
    const kills = [[100, 10, 'K98'], [400, 13, 'K98'], [600, 15, 'K98']];
    const from = hl([kills[0], kills[2]], { status: 'Captured', capturedRange: { start: 0, end: 2 } });
    expect(matchRescanHighlights(demo([from]), demo([hl(kills)])).carried[0].captured).toBeNull();
  });

  it('the same match with its start cut off keeps its work, though no kill is at its tick or time', () => {
    const KEY = '100-old';
    const lives = [[[5000, 50, 'K98'], [5400, 54, 'BAR']], [[9000, 90, 'Colt'], [9700, 97, 'K98']], [[15000, 150, 'BAR']]];
    const worked = (extra) => lives.map((kills) => hl(kills, { notes: 'n', source_key: KEY, ...extra }));
    const cut = lives.map((kills) => hl(kills.map(([tick, secs, weapon]) => [tick - 2000, secs - 20, weapon])));
    const carried = (streaks, fresh) => matchRescanHighlights({ ...demo(streaks), file_key: KEY }, { ...demo(fresh), file_key: '200-new' }).carried.length;
    expect(carried(worked(), cut)).toBe(3);
    // One life that fits says nothing.
    expect(carried(worked().slice(1), cut.slice(1))).toBe(0);
    // The lives with no work on them count, for a highlight a batch was sent with too.
    const one = worked({ notes: undefined });
    one[0].notes = 'n';
    noteSent([one[1]]);
    const result = matchRescanHighlights({ ...demo(one), file_key: KEY }, { ...demo(cut), file_key: '200-new' });
    expect([result.carried, result.pick].map((l) => l.map((c) => c.from))).toEqual([[one[0]], [one[1]]]);
    // Nor do lives that each moved by something else, or a clock that stands still.
    const apart = cut.map((s, i) => hl(s.kills.map(([tick, secs, weapon]) => [tick, secs + i * 200, weapon])));
    expect(carried(worked(), apart)).toBe(0);
    // A cut moves every kill alike: two lives of another recording that fit within a
    // second of each other don't.
    const nameless = (streaks) => streaks.map((s) => ({ ...s, victims: undefined }));
    const near = cut.map((s, i) => hl(s.kills.map(([tick, secs, weapon]) => [tick, secs + i * 0.4, weapon])));
    expect(carried(nameless(worked()), nameless(near))).toBe(0);
    const still = (streaks) => streaks.map((s, i) => ({ ...s, kills: s.kills.map(([tick, , weapon]) => [tick, 5, `${weapon} ${i}`]) }));
    expect(carried(still(worked()), still(cut))).toBe(0);
  });

  it('a match turned down doesn\'t keep the place from the work that belongs there', () => {
    const KEY = '100-old';
    const [one, two] = [1000, 6000].map((tick) => hl([[tick, tick / 100, 'K98']], { notes: `at ${tick}`, source_key: KEY }));
    const to = hl([[5500, 55, 'BAR'], [6000, 60, 'K98']]);
    const result = matchRescanHighlights({ ...demo([one, two]), file_key: KEY }, { ...demo([to]), file_key: '200-new' });
    expect(result.carried).toEqual([expect.objectContaining({ from: two, to })]);
    expect(result.uncarried).toEqual([{ from: one, reason: UNCARRIED_REASON.OTHER_MOMENT }]);

    // Nor do two turned down one after the other.
    const early = hl([[500, 5, 'K98']], { notes: 'at 500', source_key: KEY });
    const three = matchRescanHighlights({ ...demo([early, one, two]), file_key: KEY }, { ...demo([to]), file_key: '200-new' });
    expect(three.carried.map((c) => c.from)).toEqual([two]);
    expect(three.uncarried.map((u) => [u.from, u.reason])).toEqual([[early, UNCARRIED_REASON.OTHER_MOMENT], [one, UNCARRIED_REASON.OTHER_MOMENT]]);
  });

  it('a place already given isn\'t given again on a later look', () => {
    const KEY = '100-old';
    const worked = (tick, weapon) => hl([[tick, tick / 100, weapon]], { notes: weapon, source_key: KEY });
    const [x, y, z] = [worked(1000, 'K98'), worked(1200, 'BAR'), worked(3000, 'Colt')];
    const fresh = demo([hl([[1000, 10, 'K98'], [1200, 12, 'BAR']]), hl([[9000, 90, 'Colt']])]);
    const result = matchRescanHighlights({ ...demo([x, y, z]), file_key: KEY }, { ...fresh, file_key: '200-new' });
    expect(result.carried.map((c) => c.from)).toEqual([x]);
    expect(result.uncarried.map((u) => [u.from, u.reason])).toEqual(expect.arrayContaining([[y, UNCARRIED_REASON.TAKEN], [z, UNCARRIED_REASON.OTHER_MOMENT]]));
  });

  it('work made on another recording isn\'t put on the first file when it comes back', () => {
    const livesOfA = [[[5000, 50, 'K98'], [5400, 54, 'BAR']], [[9000, 90, 'Colt'], [9700, 97, 'K98']], [[15000, 150, 'Garand']]];
    const asideOfA = livesOfA.map((kills) => hl(kills, { notes: 'on A', source_key: '100-a' }));
    const onB = hl([[15060, 150.6, 'Garand']], { notes: 'on B', source_key: '200-b' });
    const back = { ...demo(livesOfA.map((kills) => hl(kills))), file_key: '100-a' };
    const result = matchRescanHighlights({ ...demo([onB]), file_key: '200-b', setAside: asideOfA }, back);
    expect(result.carried.map((c) => c.from)).toEqual(asideOfA);
    expect(result.setAside).toEqual([onB]);
  });

  it('a highlight a batch was sent with isn\'t followed into another recording', () => {
    const KEY = '100-old';
    const from = hl([[5000, 50, 'Garand']], { source_key: KEY });
    noteSent([from]);
    const at = (tick, file_key) => ({ ...demo([hl([[tick, tick / 100, 'Garand']])]), file_key });
    const pick = (fresh) => matchRescanHighlights({ ...demo([from]), file_key: KEY }, fresh).pick.length;
    expect(pick(at(5001, '150-same'))).toBe(1);
    expect(pick(at(120000, '200-new'))).toBe(0);
  });

  it('another recording put at the demo\'s path takes no work, and the first one put back gets it again', () => {
    const KEY = '100-old';
    const from = hl([[5000, 50, 'Garand']], { curation: 'Keep', notes: 'wallbang', status: 'Captured', source_key: KEY });
    const previous = { ...demo([from]), file_key: KEY };
    const stranger = { ...demo([hl([[120000, 1200, 'Garand']]), hl([[90000, 900, 'BAR']])]), file_key: '200-new' };
    const result = matchRescanHighlights(previous, stranger);
    expect(result).toMatchObject({ carried: [], uncarried: [{ from, reason: UNCARRIED_REASON.OTHER_MOMENT }], setAside: [from] });
    applyRescanWork(previous, result);
    expect(stranger.streaks[0].curation).toBeUndefined();
    expect(rescanReport([{ previous, result }]).log.join('\n')).toContain('only at another moment, or in another recording');

    keepSetAside(stranger, result.setAside);
    const back = { ...demo([hl([[5000, 50, 'Garand']])]), file_key: KEY };
    applyRescanWork(stranger, matchRescanHighlights(stranger, back));
    expect(back.streaks[0]).toMatchObject({ curation: 'Keep', notes: 'wallbang', status: 'Captured' });
  });

  it('a highlight a damaged file had cut short comes back with every kill, unless its Kill Range says otherwise', () => {
    const kills = [[100, 10, 'K98'], [400, 13, 'K98'], [600, 15, 'K98'], [800, 17.5, 'BAR']];
    const rangeAfter = (work) => {
      const [previous, fresh] = [demo([hl(kills.slice(0, 2), { start_index: 0, end_index: 1, ...work })]), demo([hl(kills)])];
      applyRescanWork(previous, matchRescanHighlights(previous, fresh));
      const [to] = fresh.streaks;
      return [to.start_index, to.end_index];
    };
    expect(rangeAfter({ curation: 'Keep' })).toEqual([0, 3]);
    expect(rangeAfter({ curation: 'Keep', start_index: 1 })).toEqual([1, 1]);
    expect(rangeAfter({ status: 'Captured' })).toEqual([0, 1]);
  });

  it('two highlights now one: a Keep takes in none of the kills the other had, which was skipped', () => {
    const kills = [[100, 10, 'K98'], [400, 13, 'K98'], [600, 15, 'Garand'], [800, 17.5, 'BAR']];
    // The new scan's times are 2 s later.
    const later = kills.map(([tick, time, weapon]) => [tick + 120, time + 2, weapon]);
    const previous = demo([
      hl(kills.slice(0, 2), { curation: 'Keep', start_index: 0, end_index: 1 }),
      hl(kills.slice(2), { curation: 'Skip', start_index: 0, end_index: 1 }),
    ]);
    const fresh = demo([hl(later)]);
    applyRescanWork(previous, matchRescanHighlights(previous, fresh));
    const [to] = fresh.streaks;
    expect([to.curation, to.start_index, to.end_index]).toEqual(['Keep', 0, 1]);
  });

  it.each([
    ['in a demo whose kill clock does not run', [0, 0, 0, 0], ['K98', 'K98', 'Garand', 'BAR'], 2, 0],
    ['also cut in two between evenly spaced kills', [10, 13, 16, 18.5, 21], ['K98', 'K98', 'K98', 'BAR', 'BAR'], 3, 1],
  ])('two highlights now one, %s: the Keep takes in none of the skipped kills', (_, times, weapons, kept, cut) => {
    const kills = times.map((time, i) => [100 * (i + 1), time, weapons[i]]);
    const previous = demo([
      hl(kills.slice(0, kept), { curation: 'Keep', start_index: 0, end_index: kept - 1 }),
      hl(kills.slice(kept), { curation: 'Skip', start_index: 0, end_index: kills.length - kept - 1 }),
    ]);
    const fresh = demo([...(cut ? [hl(kills.slice(0, cut))] : []), hl(kills.slice(cut))]);
    applyRescanWork(previous, matchRescanHighlights(previous, fresh));
    const to = fresh.streaks.at(-1);
    expect([to.curation, to.start_index, to.end_index]).toEqual(['Keep', 0, 1]);
  });

  it('a highlight cut short and now split in two gets every kill of the part it lands on', () => {
    const kills = [[100, 10, 'Grenade'], [400, 13, 'K98'], [600, 15, 'K98'], [800, 17.5, 'BAR'], [900, 19, 'BAR']];
    const previous = demo([hl(kills.slice(0, 3), { curation: 'Keep', start_index: 0, end_index: 2 })]);
    const fresh = demo([hl(kills.slice(0, 1)), hl(kills.slice(1))]);
    applyRescanWork(previous, matchRescanHighlights(previous, fresh));
    const [, to] = fresh.streaks;
    expect([to.curation, to.start_index, to.end_index]).toEqual(['Keep', 0, 3]);
  });

  it('a whole-life range over the split lands on the bigger part and is logged as narrowed', () => {
    const kills = [[100, 10, 'Grenade'], [400, 13, 'K98'], [600, 15, 'K98'], [800, 17.5, 'BAR']];
    const from = hl(kills, { notes: 'x' });
    const triple = hl(kills.slice(1));
    const previous = demo([from]);
    const result = matchRescanHighlights(previous, demo([hl(kills.slice(0, 1)), triple]));
    expect(result.carried[0]).toMatchObject({ to: triple, start_index: 0, end_index: 2, narrowed: true });
    const report = rescanReport([{ previous, result }]);
    expect(report.toast.type).toBe('success');
    expect(report.log.some((l) => l.includes('splits its Kill Range over two highlights'))).toBe(true);
  });

  it('never guesses: kills the new scan lacks are reported, with all their work', () => {
    const from = hl([[100, 10, 'K98'], [300, 12, 'K98']], { notes: 'gone', curation: 'Maybe' });
    const other = hl([[100, 10, 'K98'], [320, 12.2, 'Colt']]);
    const previous = demo([from]);
    const result = matchRescanHighlights(previous, demo([other]));
    expect(result.carried).toEqual([]);
    expect(result.uncarried).toEqual([{ from, reason: UNCARRIED_REASON.NOT_FOUND }]);
    expect(other.notes).toBeUndefined();
    const report = rescanReport([{ previous, result }]);
    expect(report.toast).toEqual({
      text: expect.stringContaining('kept the work on 0 of 1 highlight'),
      type: 'warning',
    });
    expect(report.log[0]).toBe('[rescan] kept the work on 0 of 1 highlight across 1 demo');
    expect(report.log[1]).toBe('[rescan] a.dem:');
    expect(report.log[2]).toContain('SET ASIDE');
    expect(report.log[2]).toContain('no highlight in the new scan has the same player and kills');
    expect(report.log[2]).toContain('Review: Maybe');
    expect(report.log[2]).toContain('Note: "gone"');
  });

  describe('a file damaged on disk, then the whole one put back (#1972)', () => {
    const first = [[100, 10, 'K98'], [300, 12, 'K98']];
    const last = [[9000, 90, 'BAR'], [9200, 92, 'BAR'], [9400, 94, 'BAR']];
    const work = { notes: 'the ace', curation: 'Keep', status: 'Captured', selected: true, clipName: 'ace', start_index: 1, end_index: 2 };
    /** Scans `fresh` over `previous`, as queue_scan.js does. */
    const scanOver = (previous, fresh) => {
      const result = matchRescanHighlights(previous, fresh);
      applyRescanWork(previous, result);
      keepSetAside(fresh, result.setAside);
      return { fresh, result, report: rescanReport([{ previous, result }]) };
    };

    it.each([['some', [hl(first)]], ['none', []]])('brings all the work back when the damaged file had %s of the highlights', (_, left) => {
      const original = demo([hl(first, { notes: 'one' }), hl(last, work)]);
      const broken = scanOver(original, demo(left));
      expect(broken.report.toast.type).toBe('warning');
      expect(broken.report.toast.text).toContain('come back if a later scan matches');
      expect(broken.fresh.setAside.map((s) => s.notes)).toContain('the ace');

      // The project is saved and opened in between.
      const reopened = JSON.parse(JSON.stringify(broken.fresh));
      const whole = scanOver(reopened, demo([hl(first), hl(last)]));
      expect(whole.fresh.streaks[0]).toMatchObject({ notes: 'one' });
      expect(whole.fresh.streaks[1]).toMatchObject(work);
      expect(whole.fresh.setAside).toBeUndefined();
      expect(whole.report.toast.type).toBe('success');
    });

    it('keeps it through scans that still lack it, and says so only once', () => {
      const broken = scanOver(demo([hl(last, work)]), demo([]));
      const again = scanOver(broken.fresh, demo([hl(first)]));
      expect(again.report).toEqual({ toast: null, log: [] });
      expect(again.fresh.setAside).toEqual(broken.fresh.setAside);
      expect(scanOver(again.fresh, demo([hl(last)])).fresh.streaks[0]).toMatchObject(work);
    });

    it.each([['the same', last], ['fewer', last.slice(0, 2)]])('joins it to work done since on a highlight the damaged file had with %s kills', (_, kills) => {
      const broken = scanOver(demo([hl(last, { ...work, notes: 'old', clipName: undefined })]), demo([hl(first)]));
      broken.fresh.streaks = [hl(kills, { notes: 'new', curation: 'Maybe', clipName: 'mine' })];
      const next = scanOver(broken.fresh, demo([hl(last)]));
      expect(next.fresh.streaks[0]).toMatchObject({ curation: 'Maybe', clipName: 'mine', status: 'Captured' });
      expect(next.fresh.streaks[0].notes).toMatch(/new[^]*old/);
      expect(next.fresh.setAside).toBeUndefined();
      expect(next.report.toast.type).toBe('warning');
      expect(next.report.toast.text).toContain('On 1 highlight part of the work set aside earlier was left out, because it has its own');
      expect(next.report.log.find((l) => l.startsWith('[marks]'))).toMatch(/kept its own Review mark.* over the work set aside earlier.*Review: Keep/);
    });

    const threeKills = (extra) => scanOver(demo([hl(last, extra)]), demo([hl(first)])).fresh;
    const twoAndNew = (extra) => ({ ...threeKills(extra), streaks: [hl(last.slice(0, 2), { notes: 'new' })] });
    it.each([
      ['set by hand', { notes: 'old', start_index: 1, end_index: 2 }, [1, 2]],
      ['of a clip with every kill', { status: 'Captured' }, [0, 2]],
      ['never touched', { notes: 'old' }, [0, 2]],
    ])('a highlight cut short and noted meanwhile comes back with the Kill Range %s', (_, extra, range) => {
      const next = scanOver(twoAndNew(extra), demo([hl(last)]));
      const [back] = next.fresh.streaks;
      expect([back.start_index, back.end_index]).toEqual(range);
      expect(back.notes).toContain('new');
      expect(next.report.toast.type).toBe('success');
    });

    it('of work done between two damaged scans, the newer wins and the notes are joined', () => {
      const once = scanOver(demo([hl(last, { curation: 'Skip', notes: 'old' })]), demo([hl(last.slice(0, 2))])).fresh;
      Object.assign(once.streaks[0], { curation: 'Keep', notes: 'new' });
      const twice = scanOver(once, demo([hl(first)])).fresh;
      expect(twice.setAside.map((s) => s.notes)).toEqual(['new', 'old']);
      const back = scanOver(twice, demo([hl(last)])).fresh;
      expect(back.streaks[0].curation).toBe('Keep');
      expect(back.streaks[0].notes).toMatch(/^new[^]*old/);
      expect(back.setAside).toBeUndefined();
    });

    it('the log says so when its clip has other kills than the Kill Range of the clip made since', () => {
      const since = hl(last.slice(0, 2), { status: 'Captured', start_index: 1, end_index: 1 });
      const next = scanOver({ ...threeKills({ status: 'Captured' }), streaks: [since] }, demo([hl(last)]));
      const [back] = next.fresh.streaks;
      expect([back.start_index, back.end_index]).toEqual([1, 1]);
      expect(next.report.log.join('\n')).toMatch(/the clip of the work set aside earlier has kills 1-3, not the Kill Range kept here/);
    });

    it('a status from a capture replaces one set by hand since, and the log says so', () => {
      const next = scanOver({ ...threeKills({ status: 'Captured' }), streaks: [hl(last.slice(0, 2), { status: 'Pending', statusByHand: true })] }, demo([hl(last)]));
      expect(next.fresh.streaks[0].status).toBe('Captured');
      expect(next.report.log.join('\n')).toMatch(/its status was Pending, set by hand, and is now Captured/);
    });

    it.each([
      [{ curation: 'Skip' }, { selected: true }, 'kept its own tick over'],
      [{ selected: true }, { curation: 'Skip' }, 'kept its own Skip mark over'],
    ])('names the part that stayed (%o)', (older, newer, text) => {
      const next = scanOver({ ...threeKills(older), streaks: [hl(last, newer)] }, demo([hl(last)]));
      expect(next.report.log.join('\n')).toContain(text);
    });

    it('a Kill Range narrowed since wins over the older one, and that is said', () => {
      const row = threeKills({ start_index: 1, end_index: 2, notes: 'old' });
      row.streaks = [hl(last.slice(0, 2), { start_index: 0, end_index: 0 })];
      const next = scanOver(row, demo([hl(last)]));
      expect(next.fresh.streaks[0]).toMatchObject({ start_index: 0, end_index: 0, notes: 'old' });
      expect(next.report.toast.type).toBe('warning');
    });
  });

  it('two highlights with the same pattern are not guessed', () => {
    const one = [[100, 10, 'K98']];
    const from = hl(one, { notes: 'which?' });
    const result = matchRescanHighlights(demo([from]), demo([hl([[150, 10, 'K98']]), hl([[900, 80, 'K98']])]));
    expect(result.uncarried.map((u) => u.reason)).toEqual([UNCARRIED_REASON.AMBIGUOUS]);
  });

  it('an exact match is not offered to the kill matcher again', () => {
    const kills = [[100, 10, 'K98'], [300, 12, 'K98']];
    const a = hl(kills, { notes: 'a' });
    const to = hl(kills);
    const result = matchRescanHighlights(demo([a]), demo([to]));
    expect(result.carried).toHaveLength(1);
    expect(result.uncarried).toEqual([]);
  });

  // #1972: a row can hold the work of two demos that were at its path in turn.
  describe('set-aside work stays within its recording', () => {
    const full = [[100, 10, 'K98'], [300, 12, 'K98'], [600, 15, 'K98']];
    const later = (kills, ticks) => kills.map(([tick, secs, weapon]) => [tick + ticks, secs + ticks / 100, weapon]);
    const aside = (kills, source_key) => ({ ...demo([]), setAside: [hl(kills, { notes: 'n', source_key })] });
    const fresh = (kills) => ({ ...demo([hl(kills)]), file_key: 'k-whole' });
    const moves = (kills, key, to = full) => {
      const answers = [matchSetAside, matchRescanHighlights].map((match) => match(aside(kills, key), fresh(to)));
      expect(answers[0].setAside).toEqual(answers[1].setAside);
      return answers[0].setAside.length === 0;
    };

    it('goes to a file with a kill at the same tick, a frame or two off', () => {
      expect(moves(full, 'k-whole')).toBe(true);
      expect(moves(full.slice(0, 2), 'k-short')).toBe(true);
      expect(moves(later(full, 2), 'k-cut')).toBe(true);
      expect(moves(later(full, 50), undefined)).toBe(true);
      expect(moves(later(full, 50), 'k-other')).toBe(false);
    });

    it('goes to a repaired copy, whose kills after the gap have other ticks and the same times', () => {
      const repaired = full.map(([tick, secs, weapon]) => [tick - 500, secs, weapon]);
      expect(moves(repaired, 'k-other')).toBe(true);
      expect(moves(repaired.slice(0, 1), 'k-other', full.slice(0, 1))).toBe(true);
    });

    it('goes to a highlight that has only some of its kills', () => {
      const cutInTwo = { ...demo([hl(full.slice(0, 2)), hl(full.slice(2))]), file_key: 'k-whole' };
      expect(matchSetAside(aside(full, 'k-other'), cutInTwo).setAside).toEqual([]);
    });

    // #920: a file on a bad USB stick had every kill at 0.0009 s.
    it('goes by the tick alone in a demo whose clock is stuck', () => {
      const kill = (tick, secs) => [[tick, secs, 'K98']];
      const other = hl([[90000, 0.0009, 'BAR']]);
      [0.0009, 700].forEach((secs) => {
        const stuck = (tick) => ({ ...demo([hl(kill(tick, secs)), { ...other, kills: [[90000, secs, 'BAR']] }]), file_key: 'k-whole' });
        expect(matchSetAside(aside(kill(30000, secs), 'k-other'), stuck(15000)).setAside).toHaveLength(1);
        expect(matchSetAside(aside(kill(30000, secs), 'k-other'), stuck(30002)).setAside).toEqual([]);
      });
      // A single kill, which can't show that the clock is stuck.
      expect(moves(kill(30000, 0.0009), 'k-other', kill(15000, 0.0009))).toBe(false);
    });

    it('stays when a file of its size and start has only a look-alike at another moment: that one lost the right one', () => {
      const double = (tick, secs, gap) => [[tick, secs, 'K98'], [tick + gap * 100, secs + gap, 'K98']];
      expect(moves(double(30000, 300, 3), 'k-whole', double(15000, 150, 3.3))).toBe(false);
    });

    it('a single kill needs its tick or time, also at the same size and start: a damaged copy can lack that moment', () => {
      const [one] = full;
      expect(moves([one], 'k-whole', [one])).toBe(true);
      expect(moves(later([one], 500), 'k-whole', [one])).toBe(false);
    });
  });

  it('no toast and no log when nothing rescanned had work on it', () => {
    const result = matchRescanHighlights(demo([hl([[1, 1, 'K98']])]), demo([hl([[1, 1, 'K98']])]));
    expect(rescanReport([{ previous: demo([]), result }])).toEqual({ toast: null, log: [] });
  });

  it('one toast over every rescanned demo', () => {
    const k = [[100, 10, 'K98'], [300, 12, 'K98']];
    const reports = [1, 2].map(() => {
      const previous = demo([hl(k, { notes: 'n' })]);
      return { previous, result: matchRescanHighlights(previous, demo([hl(k)])) };
    });
    expect(rescanReport(reports).toast).toEqual({
      text: 'Rescan kept the marks, notes, status and kill ranges of all 2 highlights with work on them.',
      type: 'success',
    });
  });
});
