import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({}));
vi.mock('./queue_repair_hint.js', () => ({ damagedRepairHint: () => null }));

const { damagedParts, afterRollsHittingDamage } = await import('./detail_damage_warning.js');

const damage = (secs) => ({ read_up_to_secs: secs });
// A highlight whose last kill is at `end` on the playback clock.
const streak = (end) => ({ viewdemo_times: [end - 3, end], start_index: 0, end_index: 1, kills: [[0, 0], [0, 0]] });

describe('damagedParts (#1668)', () => {
  it('lists only the damaged demos, in order, with the damage point as m:ss', () => {
    const a = { name: 'a.dem', damage: null };
    const b = { name: 'b.dem', damage: damage(507.4) };
    const c = { name: 'c.dem', damage: damage(61) };
    expect(damagedParts([a, b, c])).toEqual([{ demo: b, clock: '8:27' }, { demo: c, clock: '1:01' }]);
  });

  it('is empty for a whole demo, no demo or no list', () => {
    expect(damagedParts([{ name: 'a.dem' }])).toEqual([]);
    expect(damagedParts([])).toEqual([]);
    expect(damagedParts(null)).toEqual([]);
  });
});

describe('afterRollsHittingDamage (#1668)', () => {
  const demo = { damage: damage(300), streaks: [streak(100), streak(298), streak(297.5), streak(299.9)] };

  it('counts highlights whose post-roll reaches the damage point', () => {
    expect(afterRollsHittingDamage(demo, 1)).toBe(1); // only 299.9 + 1 passes 300
    expect(afterRollsHittingDamage(demo, 2.6)).toBe(3); // 298 and 297.5 reach it too
  });

  it('is 0 with no post-roll, for a whole demo, or for a highlight with no playback clock', () => {
    expect(afterRollsHittingDamage(demo, 0)).toBe(0);
    expect(afterRollsHittingDamage({ streaks: demo.streaks }, 5)).toBe(0);
    expect(afterRollsHittingDamage({ damage: damage(300), streaks: [{ kills: [] }] }, 5)).toBe(0);
  });

  it('uses the last selected kill, not the last kill', () => {
    const narrowed = { ...streak(299), end_index: 0 }; // selected range ends at the kill at 296
    expect(afterRollsHittingDamage({ damage: damage(300), streaks: [narrowed] }, 1)).toBe(0);
  });
});
