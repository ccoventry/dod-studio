import { describe, it, expect } from 'vitest';
import { travelSummary } from './player_travel.js';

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
