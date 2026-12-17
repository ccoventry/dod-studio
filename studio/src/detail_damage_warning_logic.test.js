import { describe, it, expect } from 'vitest';
import { damagedParts, afterRollsHittingDamage, captureTail, secondsText, tellsToRepairFirst } from './detail_damage_warning_logic.js';
import { STRINGS } from './strings.js';

const damage = (secs) => ({ read_up_to_secs: secs });

describe('tellsToRepairFirst', () => {
  it('tells to repair first only for a gap, whose repair brings back what follows it, not for a cut-off file (#1983)', () => {
    expect(tellsToRepairFirst('offered')).toBe(true);
    for (const offer of ['cut_off', 'cannot', 'split', 'running', 'none']) expect(tellsToRepairFirst(offer)).toBe(false);
  });

  it("words a cut-off file's damage line as one that plays up to the cut, which playdemo refuses (#1983)", () => {
    expect(STRINGS.REPAIR.detailDamaged('6:50', 'cut_off')).toBe("Damaged at 6:50: highlights after this aren't listed. The file was cut off there and lost its directory: Studio plays it up to there at any time. Without DoD Studio, the game's Load Demo window plays it only as the first demo after the game starts (a later one loads nothing), and the console's playdemo refuses it. Repairing it fixes both.");
  });
});
// A highlight whose last kill is at `end` on the playback clock.
const streak = (end) => ({ viewdemo_times: [end - 3, end], start_index: 0, end_index: 1, kills: [[0, 0], [0, 0]] });

describe('damagedParts (#1668)', () => {
  it('lists only the damaged demos, in order, with their place and the damage point as m:ss', () => {
    const a = { name: 'a.dem', damage: null };
    const b = { name: 'b.dem', damage: damage(507.4) };
    const c = { name: 'c.dem', damage: damage(61) };
    expect(damagedParts([a, b, c])).toEqual([{ demo: b, index: 1, clock: '8:27' }, { demo: c, index: 2, clock: '1:01' }]);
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
