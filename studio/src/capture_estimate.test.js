import { readFileSync } from 'node:fs';
import { describe, it, expect } from 'vitest';
import { streakSeconds, streakKillSeconds, rampSavedSeconds, computeRequiredCaptureBytes, AGR_BYTES_PER_FRAME, bytesPerFrameFor, separateHudFactor, RAW_SEPARATE_HUD_FACTOR, LOSSLESS_SEPARATE_HUD_FACTOR, obsBytesPerSecond } from './capture_estimate.js';

const opts = {
  preRollSeconds: 2, postRollSeconds: 0.6,
  recordStartLead: 0, recordStopTrail: 0,
  captureFps: 1, resWidth: 1, resHeight: 1,
};

describe('streakSeconds', () => {
  it('uses kill times, not frame index / tickrate (#464)', () => {
    // Frame index 50000 / 100 would say 500 s; the kills are at 312-326 s.
    const s = { start_tick: 50000, end_tick: 50900, demo_fps: 100,
      kills: [[50000, 312.4, 'K98'], [50400, 318.0, 'K98'], [50900, 325.9, 'Colt']] };
    expect(streakSeconds(s)).toEqual([312.4, 325.9]);
  });

  it('follows the Kill Range', () => {
    const s = { kills: [[1, 10, 'a'], [2, 20, 'b'], [3, 30, 'c']], start_index: 1, end_index: 1 };
    expect(streakSeconds(s)).toEqual([20, 20]);
  });

  it('falls back to ticks for a streak with no kills', () => {
    expect(streakSeconds({ start_tick: 100, end_tick: 300, demo_fps: 100, kills: [] })).toEqual([1, 3]);
  });
});

describe('computeRequiredCaptureBytes', () => {
  const streak = (a, b) => ({ selected: true, kills: [[0, a, 'x'], [0, b, 'y']] });

  it('bills each separate highlight for its own length', () => {
    const demos = [{ streaks: [streak(10, 14), streak(100, 103)] }];
    // 3 bytes per frame at 1x1: (4 + 3) s x 1 fps x 3 bytes.
    expect(computeRequiredCaptureBytes(demos, opts)).toBe(21);
  });

  it('merges highlights whose rolls overlap, so shared footage is billed once', () => {
    const demos = [{ streaks: [streak(10, 14), streak(15, 16)] }];
    expect(computeRequiredCaptureBytes(demos, opts)).toBe(18); // 10..16
  });

  it('bills two players of an HLTV demo for a take each, though they fight at the same time', () => {
    const of = (name, slot, more) => ({ ...streak(10, 14), target_player: name, player_index: slot, spectated: true, ...more });
    expect(computeRequiredCaptureBytes([{ streaks: [of('a', 1), of('b', 2)] }], opts)).toBe(24);
    // Two slots with one name are two passes, and in a POV demo the slot says nothing.
    expect(computeRequiredCaptureBytes([{ streaks: [of('a', 1), of('a', 2)] }], opts)).toBe(24);
    expect(computeRequiredCaptureBytes([{ streaks: [of('a', 1, { spectated: false }), of('a', 2, { spectated: false })] }], opts)).toBe(12);
  });

  it('ignores unselected highlights', () => {
    const demos = [{ streaks: [{ ...streak(10, 14), selected: false }] }];
    expect(computeRequiredCaptureBytes(demos, opts)).toBe(0);
  });

  it('bills AGR mode by its own bytes per frame, not the resolution', () => {
    const demos = [{ streaks: [streak(10, 14)] }];
    const agr = { ...opts, bytesPerFrame: AGR_BYTES_PER_FRAME };
    expect(computeRequiredCaptureBytes(demos, agr)).toBe(4 * AGR_BYTES_PER_FRAME);
  });
});

describe('separateHudFactor', () => {
  it('counts the HUD streams where HLAE writes them to disk', () => {
    expect(separateHudFactor('frame_sequence', 'utvideo', true)).toBe(3);
    expect(separateHudFactor('direct_to_video', 'rawvideo', true)).toBe(3);
    expect(separateHudFactor('direct_to_video', 'utvideo', true)).toBe(1.5);
    expect(separateHudFactor('obs', 'utvideo', true)).toBe(1);
    expect(separateHudFactor('agr', 'utvideo', true)).toBe(1);
  });

  it('has the factors the batch bills by', () => {
    const disk = readFileSync(new URL('../../native/src/sys/disk.rs', import.meta.url), 'utf8');
    const rust = (name) => Number(disk.match(new RegExp(`const ${name}: f64 = ([\\d.]+);`))?.[1]);
    expect(rust('RAW_SEPARATE_HUD_FACTOR')).toBe(RAW_SEPARATE_HUD_FACTOR);
    expect(rust('LOSSLESS_SEPARATE_HUD_FACTOR')).toBe(LOSSLESS_SEPARATE_HUD_FACTOR);
  });

  it('leaves a take with the HUD in its picture as it is', () => {
    expect(separateHudFactor('frame_sequence', 'utvideo', false)).toBe(1);
    expect(separateHudFactor('direct_to_video', 'utvideo', false)).toBe(1);
  });

  it('multiplies what the batch needs', () => {
    const demos = [{ streaks: [{ selected: true, kills: [[0, 10, 'x'], [0, 14, 'y']] }] }];
    expect(computeRequiredCaptureBytes(demos, { ...opts, streamsFactor: 3 }))
      .toBe(3 * computeRequiredCaptureBytes(demos, opts));
  });
});

describe('bytesPerFrameFor (#1096)', () => {
  it('bills a compressed video take at two thirds of raw, and raw frames as raw', () => {
    expect(bytesPerFrameFor('direct_to_video', 'utvideo', 2560, 1440)).toBe(2560 * 1440 * 2);
    expect(bytesPerFrameFor('direct_to_video', 'ffv1', 10, 10)).toBe(200);
    expect(bytesPerFrameFor('direct_to_video', 'x264_lossless', 10, 10)).toBe(200);
    expect(bytesPerFrameFor('direct_to_video', 'rawvideo', 10, 10)).toBeUndefined();
    expect(bytesPerFrameFor('frame_sequence', 'utvideo', 10, 10)).toBeUndefined();
    expect(bytesPerFrameFor('obs', 'utvideo', 10, 10)).toBeUndefined();
    expect(bytesPerFrameFor('agr', 'utvideo', 10, 10)).toBe(AGR_BYTES_PER_FRAME);
  });
});

describe('an OBS take is billed by quality and length (#1096)', () => {
  // One highlight billed for exactly 10 s: lead 0, 10 s of kills, trail 0.
  const demos = [{ streaks: [{ selected: true, kills: [[0, 100], [0, 110]], start_index: 0, end_index: 1 }] }];
  const base = { preRollSeconds: 0, postRollSeconds: 0, recordStartLead: 0, recordStopTrail: 0, captureFps: 120, resWidth: 2560, resHeight: 1440 };
  const bill = (quality, w, h, fps) => computeRequiredCaptureBytes(demos, {
    ...base, resWidth: w, resHeight: h, captureFps: fps, bytesPerSecond: obsBytesPerSecond(quality, w, h, fps),
  });

  it('agrees with the backend, figure for figure (builder/tests.rs pins the same numbers)', () => {
    expect(bill('standard', 2560, 1440, 120)).toBe(633_333_334);
    expect(bill('standard', 3840, 2160, 240)).toBe(2_850_000_000);
    expect(bill('standard', 1280, 720, 60)).toBe(633_333_334);
  });

  it('is above the largest take measured per quality, within 25%', () => {
    const measured = { small: 1900, standard: 3170, high: 4740, max: 5720, obs_simple: 3340 };
    for (const [quality, mb] of Object.entries(measured)) {
      const minute = obsBytesPerSecond(quality, 2560, 1440, 120) * 60;
      expect(minute).toBeGreaterThan(mb * 1e6);
      expect(minute).toBeLessThan(mb * 1e6 * 1.25);
    }
  });

  it('bills an unknown quality as Standard', () => {
    expect(obsBytesPerSecond('', 2560, 1440, 120)).toBe(obsBytesPerSecond('standard', 2560, 1440, 120));
  });
});

describe('fast-forwarded gaps between kills (#831)', () => {
  const gaps = { overSeconds: 8, speed: 4 };

  it('saves three quarters of the stretch between the margins at 4x', () => {
    // Kills 20 s apart: 2 s after to 4 s before leaves 14 s, recorded in 3.5.
    expect(rampSavedSeconds([10, 30], gaps)).toBeCloseTo(10.5);
  });

  it('saves nothing with gaps kept, a short gap, or nothing between the margins', () => {
    expect(rampSavedSeconds([10, 30], null)).toBe(0);
    expect(rampSavedSeconds([10, 18], gaps)).toBe(0);
    expect(rampSavedSeconds([10, 15], { overSeconds: 3, speed: 4 })).toBe(0);
  });

  it("takes the highlight's selected kills", () => {
    const s = { kills: [[1, 10, 'a'], [2, 20, 'b'], [3, 30, 'c']], start_index: 1, end_index: 2 };
    expect(streakKillSeconds(s)).toEqual([20, 30]);
    expect(streakKillSeconds({ kills: [] })).toEqual([]);
  });

  it('bills a take less its sped-up gaps', () => {
    const demos = [{ streaks: [{ selected: true, kills: [[0, 10, 'x'], [0, 30, 'y']] }] }];
    // 20 s take, less 10.5 s saved: 9.5 s -> 10 frames at 1 fps, 3 bytes each.
    expect(computeRequiredCaptureBytes(demos, { ...opts, killGaps: gaps })).toBe(30);
    expect(computeRequiredCaptureBytes(demos, opts)).toBe(60);
  });

  it('finds the gap between two highlights merged into one take', () => {
    const demos = [{ streaks: [
      { selected: true, kills: [[0, 10, 'x']] },
      { selected: true, kills: [[0, 25, 'y']] },
    ] }];
    const rolls = { ...opts, preRollSeconds: 10, postRollSeconds: 10 };
    // One 15 s take; its 15 s gap saves 9 s x 3/4: 8.25 s -> 9 frames.
    expect(computeRequiredCaptureBytes(demos, { ...rolls, killGaps: gaps })).toBe(27);
    expect(computeRequiredCaptureBytes(demos, rolls)).toBe(45);
  });
});
