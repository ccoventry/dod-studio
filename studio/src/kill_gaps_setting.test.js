import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { killGapsFrom, estimateKillGaps, KILL_GAPS_DEFAULTS, MAX_KILL_GAP_SPEED } from './kill_gaps_setting.js';

describe('killGapsFrom', () => {
  it('starts with gaps kept, over 8 s at 4x', () => {
    expect(killGapsFrom(undefined)).toEqual({ mode: 'keep', over_seconds: 8, speed: 4 });
    expect(KILL_GAPS_DEFAULTS.mode).toBe('keep');
  });

  it('keeps usable values and reads numbers typed as text', () => {
    expect(killGapsFrom({ mode: 'fast_forward', over_seconds: '12', speed: '2.5' }))
      .toEqual({ mode: 'fast_forward', over_seconds: 12, speed: 2.5 });
  });

  it('puts back the default for an unusable field', () => {
    expect(killGapsFrom({ mode: 'cut', over_seconds: 0, speed: 1 }))
      .toEqual({ mode: 'keep', over_seconds: 8, speed: 4 });
    expect(killGapsFrom({ over_seconds: 'lots', speed: NaN }).over_seconds).toBe(8);
  });

  it('reads a speed past the 4x the game stops at as 4x', () => {
    for (const speed of [4.5, 8, 16, 40]) {
      expect(killGapsFrom({ mode: 'fast_forward', speed }).speed).toBe(4);
    }
  });

  it('stops at the same speed as the backend and the box', () => {
    const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
    const rust = read('../../native/src/patch/types.rs').match(/MAX_KILL_GAP_SPEED: f32 = ([\d.]+);/);
    const box = read('../index.html').match(/<input[^>]*id="config-kill-gap-speed"[^>]*>/);
    expect(Number(rust?.[1])).toBe(MAX_KILL_GAP_SPEED);
    expect(Number(box?.[0].match(/max="([^"]*)"/)?.[1])).toBe(MAX_KILL_GAP_SPEED);
  });
});

describe('estimateKillGaps', () => {
  it('bills sped-up gaps only for Fast-forward on a Seek Between Clips batch', () => {
    const ff = { mode: 'fast_forward', over_seconds: 10, speed: 4 };
    expect(estimateKillGaps(ff, true)).toEqual({ overSeconds: 10, speed: 4 });
    expect(estimateKillGaps(ff, false)).toBeNull();
    expect(estimateKillGaps({ ...ff, mode: 'keep' }, true)).toBeNull();
    // The estimate bills what the game records, not a faster saved speed.
    expect(estimateKillGaps({ ...ff, speed: 16 }, true)).toEqual({ overSeconds: 10, speed: 4 });
  });
});
