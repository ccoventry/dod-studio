import { describe, it, expect } from 'vitest';
import { keepQueuedPieceWork, matchSplitHighlights } from './split_carry.js';
import { applyMatchedWork } from './set_aside_work.js';
import { repairCarryReport } from './repair_carry.js';

const hl = (kills, extra = {}) => ({
  player_index: 3,
  target_player: 'm00cat',
  steam_id: '76561197972576011',
  kills,
  victims: kills.map((k) => `shot with ${k[2]}`),
  timeline_string: kills.map((k) => k[2]).join(', '),
  ...extra,
});
const original = (streaks) => ({ path: 'D:/demos/match.dem', map_name: 'dod_anzio', tickrate: 100, streaks });
const repaired = (streaks) => [{ path: 'D:/demos/match_repaired.dem', map_name: 'dod_anzio', streaks, splitIndex: 0 }];

describe('repairCarryReport (#15)', () => {
  it('keeps the work on a highlight the repaired demo has at the same time', () => {
    const from = hl([[9000, 90, 'K98'], [9300, 93, 'BAR']], { curation: 'Keep' });
    const after = hl([[90000, 900, 'Thompson'], [90200, 902, 'Thompson']]);
    const result = matchSplitHighlights(original([from]), repaired([hl(from.kills), after]));
    const report = repairCarryReport(original([from]), result, 'D:/demos/match_repaired.dem');
    expect(report.toast.type).toBe('success');
    expect(report.log).toEqual(['[repair] match.dem -> match_repaired.dem: kept the work on 1 of 1 highlight']);
  });

  it('says what a repaired demo already in the queue kept of its own, in a repair\'s words (#1735, Add its repair)', () => {
    const from = hl([[9000, 90, 'K98'], [9300, 93, 'BAR']], { curation: 'Skip', clipName: 'old' });
    const own = hl(from.kills, { curation: 'Keep' });
    const result = keepQueuedPieceWork(matchSplitHighlights(original([from]), repaired([own])), ['D:/demos/match_repaired.dem']);
    applyMatchedWork(original([from]), result);
    expect(own).toMatchObject({ curation: 'Keep', clipName: 'old' });
    const report = repairCarryReport(original([from]), result, 'D:/demos/match_repaired.dem');
    expect(report.toast.type).toBe('warning');
    expect(report.toast.text).toContain("On 1 highlight the repaired demo already in the queue kept its own work over the damaged demo's");
    expect(report.toast.text).not.toContain('set aside earlier');
    expect(report.log).toContainEqual(expect.stringMatching(/^\[repair\] .*match_repaired\.dem was already in the queue and kept its own Review mark\. The damaged demo had: Review: Skip/));
  });

  it('brings back work a rescan of the damaged file set aside, on a highlight Repair found again (#1972)', () => {
    const aside = hl([[9000, 90, 'K98'], [9300, 93, 'BAR']], { notes: 'nice' });
    const found = hl(aside.kills);
    const damaged = { ...original([]), setAside: [aside] };
    const result = matchSplitHighlights(damaged, repaired([found]));
    expect(result.carried).toEqual([expect.objectContaining({ from: aside, to: found })]);
    expect(repairCarryReport(damaged, result, 'x').toast.type).toBe('success');
  });

  it('finds a one-kill highlight set aside by the time its neighbours moved, and keeps the rest with the repaired demo (#1972)', () => {
    const [one, two, lost] = [hl([[9000, 90, 'K98']], { notes: 'one' }), hl([[9500, 95, 'BAR'], [9700, 97, 'BAR']], { notes: 'two' }), hl([[99000, 990, 'BAR']], { notes: 'lost' })];
    const damaged = { ...original([]), setAside: [one, two, lost] };
    const again = [hl(one.kills), hl([[20000, 200, 'K98']]), hl(two.kills)];
    const result = matchSplitHighlights(damaged, repaired(again));
    expect(result.carried.map((c) => [c.from, c.to])).toEqual([[one, again[0]], [two, again[2]]]);
    expect(result.setAside).toEqual([lost]);
    expect(result.holder.path).toBe('D:/demos/match_repaired.dem');
    const report = repairCarryReport(damaged, result, 'D:/demos/match_repaired.dem');
    expect(report.toast.text).toContain('kept the work on 2 of 3 highlights. The other 1 couldn\'t be matched in the repaired demo: its marks and notes stay with match_repaired.dem');
    expect(report.log.filter((line) => line.includes('SET ASIDE'))).toHaveLength(1);
  });

  it('gives work made on another demo that was at that path to no highlight of this one (#1972)', () => {
    const row = (source_key) => ({ ...original([]), file_key: 'k-now', setAside: [hl([[9000, 90, 'K98']], { notes: 'n', source_key })] });
    const lookAlike = () => repaired([hl([[20000, 200, 'K98']])]);
    const other = matchSplitHighlights(row('k-before'), lookAlike());
    expect(other.carried).toEqual([]);
    expect(other.setAside.map((s) => s.notes)).toEqual(['n']);
    expect(repairCarryReport(row('k-before'), other, 'x').log[1]).toMatch(/SET ASIDE .*: the same player and kills are there only at another moment/);
    // Nor to another moment of this one, which Repair couldn't bring back.
    expect(matchSplitHighlights(row('k-now'), lookAlike()).carried).toEqual([]);
    // Found again: Repair keeps a kill's time, and moves its tick after a gap.
    const again = () => repaired([hl([[5000, 90, 'K98']])]);
    ['k-now', 'k-before'].forEach((key) => expect(matchSplitHighlights(row(key), again()).carried).toHaveLength(1));
  });

  it('names each highlight whose work was not kept', () => {
    const from = hl([[9000, 90, 'K98']], { notes: 'nice' });
    const result = matchSplitHighlights(original([from]), repaired([]));
    const report = repairCarryReport(original([from]), result, 'D:/demos/match_repaired.dem');
    expect(report.toast.type).toBe('warning');
    expect(report.log[1]).toMatch(/^\[repair\] {3}SET ASIDE .* m00cat \(K98\): no highlight in the repaired demo/);
  });

  it('says nothing when no highlight had work on it', () => {
    const result = matchSplitHighlights(original([hl([[1, 1, 'K98']])]), repaired([]));
    expect(repairCarryReport(original([]), result, 'x')).toEqual({ toast: null, log: [] });
  });
});
