import { describe, it, expect } from 'vitest';
import { travelSummary } from './player_travel.js';
import { STRINGS } from './strings.js';

describe('travelSummary (#448)', () => {
  it('turns world units into metres and keeps the time followed', () => {
    const s = travelSummary({ distance: 39370.1, seconds: 600 });
    expect(s.metres).toBeCloseTo(1000, 0);
    expect(s.seconds).toBe(600);
  });
  it('is null when the player was not followed, or the field is missing', () => {
    expect(travelSummary({ distance: 0, seconds: 0 })).toBeNull();
    expect(travelSummary({ distance: 5, seconds: 0.5 })).toBeNull();
    expect(travelSummary(undefined)).toBeNull();
    expect(travelSummary({})).toBeNull();
  });
  it('counts a player who stood still the whole time as followed, 0 m', () => {
    expect(travelSummary({ distance: 0, seconds: 90 })).toEqual({ metres: 0, seconds: 90 });
  });
});

describe('the card value (#448)', () => {
  const value = STRINGS.ANALYZER.travelValue;
  it('rounds before choosing between metres and kilometres', () => {
    expect(value(999.4)).toBe('999 m');
    expect(value(999.6)).toBe('1.00 km');
    expect(value(1234)).toBe('1.23 km');
    expect(value(0)).toBe('0 m');
  });
});
