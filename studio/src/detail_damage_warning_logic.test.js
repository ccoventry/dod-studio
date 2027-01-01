import { describe, it, expect } from 'vitest';
import { damagedParts, afterRollsHittingDamage, captureTail, secondsText, tellsToRepairFirst } from './detail_damage_warning_logic.js';
import { STRINGS } from './strings.js';

const damage = (secs) => ({ read_up_to_secs: secs });

describe('tellsToRepairFirst', () => {
  it('tells to repair first only for a gap, whose repair brings back what follows it, not for a cut-off file (#1983)', () => {
    expect(tellsToRepairFirst('offered')).toBe(true);
    for (const offer of ['checking', 'cut_off', 'cannot', 'split', 'running', 'none']) expect(tellsToRepairFirst(offer)).toBe(false);
  });

  it('does not tell to repair first once a repair was tried (#1974)', () => {
    expect(tellsToRepairFirst('offered', { verdict: 'failed', error: 'x' })).toBe(false);
  });

  it('says which map the damage is in when the demo has several (#2273)', () => {
    const maps = (...signon_maps) => damagedParts([{ damage: damage(364), signon_maps }])[0].map;
    expect(maps('dod_anzio', 'dod_kalt')).toEqual({ name: 'dod_kalt', number: 2 });
    expect(maps('dod_anzio')).toBe(null);
    const R = STRINGS.REPAIR;
    expect(R.detailDamaged(R.detailPlace('6:04', 'dod_kalt', 2), 'checking')).toBe("Damaged at 6:04 on dod_kalt (map 2): highlights after this aren't listed.");
  });

  it("words a cut-off file's damage line as one that plays up to the cut (#1983)", () => {
    expect(STRINGS.REPAIR.detailDamaged('6:50', 'cut_off')).toBe("Damaged demo: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console.");
    expect(STRINGS.REPAIR.detailPartDamaged({ number: 1, count: 2, name: 'a.dem' }, '6:50', 'cut_off')).toBe("Part 1/2 (a.dem) is damaged: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console.");
  });
});
// What the damage line says of Repair (#1974): no promise, nothing before the
// check answers, and what a repair came to once one was tried.
describe("the damage line's Repair words (#1974)", () => {
  const R = STRINGS.REPAIR;
  const line = "Damaged at 5:00: highlights after this aren't listed.";

  it('offers Repair without promising it brings the highlights back', () => {
    expect(R.detailDamaged('5:00', 'offered')).toBe(`${line} Repair may recover some of them.`);
    expect(R.detailPartDamaged({ number: 2, count: 2, name: 'b.dem' }, '5:00', 'offered')).toBe("Part 2/2 (b.dem) is damaged at 5:00: highlights after this aren't listed. Repair may recover some of them.");
  });

  it('says nothing of Repair until the check answers', () => {
    expect(R.detailDamaged('5:00', 'checking')).toBe(line);
  });

  it('says a refused or failed repair could not fix it, in place of the offer', () => {
    expect(R.detailDamaged('5:00', 'offered', { verdict: 'refused', reasons: ['3 entity counts disagree'] }))
      .toBe(`${line} Repair couldn't fix it: the repaired copy failed a check (3 entity counts disagree), so nothing was saved.`);
    expect(R.detailDamaged('5:00', 'offered', { verdict: 'failed', error: 'the demo start does not read' }))
      .toBe(`${line} Repair failed: the demo start does not read.`);
  });

  it('ends a failed line with one full stop, whatever the error ends with', () => {
    expect(R.detailDamaged('5:00', 'offered', { verdict: 'failed', error: 'a.dem: cannot read the file. ' }))
      .toBe(`${line} Repair failed: a.dem: cannot read the file.`);
  });

  it('says a saved repair that ends at the break recovered nothing after it', () => {
    const tried = { verdict: 'repaired', name: 'a_repaired.dem', gaps: 0, endsEarly: true };
    expect(R.detailDamaged('5:00', 'offered', tried))
      .toBe(`${line} Repair saved a_repaired.dem, but the rest of the recording after this could not be read, so nothing after it was recovered.`);
    // Some of the recording is back, not some highlights: that stretch may hold none.
    expect(R.detailDamaged('5:00', 'offered', { ...tried, gaps: 2 }))
      .toBe(`${line} Repair saved a_repaired.dem: it recovers some of the recording after this, then the recording breaks again and the rest could not be read, so the repair ends there.`);
    expect(R.detailDamaged('5:00', 'offered', { ...tried, endsEarly: false })).toBe(`${line} Repair saved a_repaired.dem next to it.`);
  });

  it('keeps the running, split and cannot words over what a try came to', () => {
    const tried = { verdict: 'failed', error: 'x' };
    expect(R.detailDamaged('5:00', 'running', tried)).toBe(`${line} Repairing...`);
    expect(R.detailDamaged('5:00', 'cannot', tried)).toBe(`${line} Repair can't fix this damage.`);
  });

  it("puts what a try came to in place of a cut-off demo's offer to repair", () => {
    const plays = 'Damaged demo: cut off at 6:50. It plays up to there.';
    expect(R.detailDamaged('6:50', 'cut_off', { verdict: 'failed', error: 'x' })).toBe(`${plays} Repair failed: x.`);
    expect(R.detailDamaged('6:50', 'cut_off', { verdict: 'refused', reasons: ['no frames'] }))
      .toBe(`${plays} Repair couldn't fix it: the repaired copy failed a check (no frames), so nothing was saved.`);
    expect(R.detailPartDamaged({ number: 1, count: 2, name: 'a.dem' }, '6:50', 'cut_off', { verdict: 'failed', error: 'x' }))
      .toBe('Part 1/2 (a.dem) is damaged: cut off at 6:50. It plays up to there. Repair failed: x.');
  });

  it('says a saved repair of a cut-off demo opens from the console, not that it lost anything', () => {
    // A cut-off file's repair has no gap and ends at the cut (analysis::repair).
    const tried = { verdict: 'repaired', name: 'cut_repaired.dem', gaps: 0, endsEarly: true };
    expect(R.detailDamaged('6:50', 'cut_off', tried))
      .toBe('Damaged demo: cut off at 6:50. It plays up to there. Repair saved cut_repaired.dem next to it; that copy opens from the console.');
    expect(R.detailPartDamaged({ number: 2, count: 2, name: 'cut.dem' }, '6:50', 'cut_off', tried))
      .toBe('Part 2/2 (cut.dem) is damaged: cut off at 6:50. It plays up to there. Repair saved cut_repaired.dem next to it; that copy opens from the console.');
  });

  it("no Damaged Demos hint or Repair tooltip promises the whole demo plays", () => {
    for (const text of [R.HINT, R.queueButtonTitle('5:00'), R.ANALYZER_BUTTON_TITLE]) {
      expect(text).not.toMatch(/plays to the end|to see them/);
    }
    expect(R.queueButtonTitle('5:00')).toContain('If Repair can fix it');
    // True for a file only cut off at its end (no more of it plays) and for
    // a repair that fails a check (nothing is saved).
    expect(R.HINT).not.toMatch(/more of it plays/);
    expect(R.HINT).toContain('Repair cuts the gaps out and joins what reads after them; where the rest of the recording after a gap can\'t be read, the repair ends there, and a repair that fails a check is not saved.');
  });
});

// A highlight whose last kill is at `end` on the playback clock.
const streak = (end) => ({ viewdemo_times: [end - 3, end], start_index: 0, end_index: 1, kills: [[0, 0], [0, 0]] });

describe('damagedParts (#1668)', () => {
  it('lists only the damaged demos, in order, with their place and the damage point as m:ss', () => {
    const a = { name: 'a.dem', damage: null };
    const b = { name: 'b.dem', damage: damage(507.4) };
    const c = { name: 'c.dem', damage: damage(61) };
    expect(damagedParts([a, b, c])).toEqual([{ demo: b, index: 1, clock: '8:27', map: null }, { demo: c, index: 2, clock: '1:01', map: null }]);
  });

  it('is empty for a whole demo, no demo or no list', () => {
    expect(damagedParts([{ name: 'a.dem' }])).toEqual([]);
    expect(damagedParts([])).toEqual([]);
    expect(damagedParts(null)).toEqual([]);
  });
});

describe('captureTail (#1668)', () => {
  it('is Stop Trail plus Post-roll', () => {
    expect(captureTail(5, 1)).toBe(6);
    expect(captureTail(0, 2.5)).toBe(2.5);
  });
  it('is 0 for nothing, negatives or junk', () => {
    expect(captureTail(0, 0)).toBe(0);
    expect(captureTail(-3, 1)).toBe(0);
    expect(captureTail(undefined, 'x')).toBe(0);
  });
});

describe('afterRollsHittingDamage (#1668)', () => {
  const demo = { damage: damage(300), streaks: [streak(100), streak(298), streak(297.5), streak(299.9)] };

  it('counts none of the first map, which is whole, when a later map is damaged (#2299)', () => {
    const streaks = [{ kills: [[100, 590, 'K98']], viewdemo_times: [590] }];
    const at81s = { damage: damage(81), streaks };
    expect(afterRollsHittingDamage({ ...at81s, signon_maps: ['dod_anzio'] }, 6)).toBe(1);
    expect(afterRollsHittingDamage({ ...at81s, signon_maps: ['dod_anzio', 'dod_kalt'] }, 6)).toBe(0);
  });

  it('counts highlights whose capture tail reaches the damage point', () => {
    expect(afterRollsHittingDamage(demo, 1)).toBe(1); // only 299.9 + 1 passes 300
    expect(afterRollsHittingDamage(demo, 2.6)).toBe(3); // 298 and 297.5 reach it too
  });

  it('counts a highlight 3 s before the damage with Stop Trail 5 + Post-roll 1, not one 7 s before', () => {
    const d = { damage: damage(300), streaks: [streak(297), streak(293)] };
    expect(afterRollsHittingDamage(d, captureTail(5, 1))).toBe(1);
    expect(afterRollsHittingDamage(d, 7.5)).toBe(2);
  });

  it('is 0 with no tail, for a whole demo, or for a highlight with no playback clock', () => {
    expect(afterRollsHittingDamage(demo, 0)).toBe(0);
    expect(afterRollsHittingDamage({ streaks: demo.streaks }, 5)).toBe(0);
    expect(afterRollsHittingDamage({ damage: damage(300), streaks: [{ kills: [] }] }, 5)).toBe(0);
  });

  it('uses the last selected kill, not the last kill', () => {
    const narrowed = { ...streak(299), end_index: 0 }; // selected range ends at the kill at 296
    expect(afterRollsHittingDamage({ damage: damage(300), streaks: [narrowed] }, 1)).toBe(0);
  });

  it('counts only the highlights the list shows', () => {
    const late = { ...streak(299), target_player: 'Late' };
    const early = { ...streak(299.5), target_player: 'Other' };
    const d = { damage: damage(300), streaks: [late, early] };
    expect(afterRollsHittingDamage(d, 2, (s) => s.target_player === 'Late')).toBe(1);
    expect(afterRollsHittingDamage(d, 2, () => false)).toBe(0);
  });
});

describe('secondsText (#1668)', () => {
  it('prints one decimal at most, without a trailing .0', () => {
    expect(secondsText(1.7999999)).toBe('1.8');
    expect(secondsText(5)).toBe('5');
    expect(secondsText(6.04)).toBe('6');
  });
});
