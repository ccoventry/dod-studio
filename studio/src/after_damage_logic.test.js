import { describe, it, expect } from 'vitest';
import { afterDamageFacts, noHighlightsText, startsBefore } from './after_damage_logic.js';
import { TRY } from './after_damage_tries.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;
const found = (...names) => ({ status: TRY.FOUND, maps: 1, streaks: names.map((target_player) => ({ target_player })) });

describe('what the warning says of the highlights after the damage (#2299)', () => {
  it('counts them, and those the Player filter shows', () => {
    expect(afterDamageFacts(null)).toBeNull();
    expect(afterDamageFacts({ status: TRY.UNREADABLE })).toBeNull();
    expect(afterDamageFacts({ status: TRY.LOOKING, fraction: 0.406 })).toEqual({ percent: 40 });
    expect(afterDamageFacts(found('bud', 'milo', 'bud'), (s) => s.target_player === 'bud')).toEqual({ count: 3, shown: 2, laterMaps: false });
    expect(afterDamageFacts({ ...found('bud'), maps: 2 }).laterMaps).toBe(true);
  });

  it('names the number Repair brings back, and says so when there are none', () => {
    const say = (offer, after) => R.detailDamaged('5:00', offer, null, after);
    expect(say('offered', { count: 7, shown: 7 })).toBe('Damaged at 5:00. Repair brings back 7 highlights after this, greyed at the end of the list.');
    expect(say('offered', { count: 1, shown: 0 })).toBe('Damaged at 5:00. Repair brings back 1 highlight after this (the Player box hides it).');
    expect(say('offered', { count: 0, shown: 0 })).toBe('Damaged at 5:00. Repair brings back more of the recording, with no highlights in it.');
    expect(say('running', { count: 7, shown: 7 })).toMatch(/end of the list\. Repairing\.\.\.$/);
    expect(R.detailPartDamaged({ number: 2, count: 2, name: 'b.dem' }, '5:00', 'offered', null, { count: 2, shown: 2 }))
      .toBe('Part 2/2 (b.dem) is damaged at 5:00. Repair brings back 2 highlights after this, greyed at the end of the list.');
  });

  it('says how many of them the Player box shows', () => {
    expect(R.detailDamaged('5:00', 'offered', null, { count: 7, shown: 2 })).toBe('Damaged at 5:00. Repair brings back 7 highlights after this, 2 of them greyed at the end of the list (the Player box hides the rest).');
    expect(STRINGS.AFTER_DAMAGE.heading({ shown: 2, count: 7 }, '5:00', null)).toBe('2 of 7 highlights after the damage at 5:00. Repair the demo to use them.');
    expect(STRINGS.AFTER_DAMAGE.heading({ shown: 1, count: 1 }, '5:00', null)).toBe('1 highlight after the damage at 5:00. Repair the demo to use it.');
  });

  it("says the count is the first map's when the recording goes on to more", () => {
    const say = (count) => R.detailDamaged('5:00', 'offered', null, { count, shown: count, laterMaps: true });
    expect(say(0)).toBe('Damaged at 5:00. Repair brings back more of the recording, with no highlights on its first map. Repair & Split can list more from its later maps.');
    expect(say(3)).toBe('Damaged at 5:00. Repair brings back 3 highlights after this, greyed at the end of the list. Repair & Split can list more from its later maps.');
  });

  it('keeps the words it had while nothing is known, and says when it looks', () => {
    expect(R.detailDamaged('5:00', 'offered')).toBe("Damaged at 5:00: highlights after this aren't listed. Repair may recover some of them.");
    expect(R.detailDamaged('5:00', 'offered', null, { percent: 0 })).toBe("Damaged at 5:00: highlights after this aren't listed. Looking for what Repair brings back…");
  });

  it('says of a damaged demo without highlights that there are none before the damage', () => {
    const whole = { path: 'a.dem', damage: null };
    expect(noHighlightsText([whole])).toBe('No highlights detected in this demo.');
    expect(noHighlightsText([whole, { path: 'b.dem', damage: { read_up_to_secs: 20 } }])).toBe('No highlights detected before the damage.');
  });

  it('knows a highlight that starts before the damage', () => {
    const damage = { read_up_to_secs: 300.4 };
    expect(startsBefore({ viewdemo_times: [299, 310] }, damage)).toBe(true);
    expect(startsBefore({ viewdemo_times: [301, 310] }, damage)).toBe(false);
    expect(startsBefore({}, damage)).toBe(false);
  });
});
