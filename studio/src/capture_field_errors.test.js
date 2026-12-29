import { describe, it, expect } from 'vitest';
import { captureFieldProblems, hasOddSize } from './capture_field_errors.js';

describe('captureFieldProblems', () => {
  it('flags every blank field', () => {
    const p = captureFieldProblems({ hlPath: '', hlaePath: '  ', driveCount: 0 });
    expect(p.hl).toBeTruthy();
    expect(p.hlae).toBeTruthy();
    expect(p.drive).toBeTruthy();
    expect(p.agr).toBe('');
  });
  it('flags a blank, zero or invalid AGR FPS only in AGR mode', () => {
    const ok = { hlPath: 'C:/x/hl.exe', hlaePath: 'C:/y/hlae.exe', driveCount: 1 };
    for (const agrFps of [0, NaN, -3, undefined]) {
      expect(captureFieldProblems({ ...ok, captureMode: 'agr', agrFps }).agr).toMatch(/AGR FPS/);
      expect(captureFieldProblems({ ...ok, captureMode: 'frame_sequence', agrFps }).agr).toBe('');
      expect(captureFieldProblems({ ...ok, captureMode: 'obs', agrFps }).agr).toBe('');
    }
    expect(captureFieldProblems({ ...ok, captureMode: 'agr', agrFps: 30 }).agr).toBe('');
  });
  it('flags an odd Width or Height, which ProRes and H.264 renders refuse, naming the even sizes beside it', () => {
    const ok = { hlPath: 'C:/x/hl.exe', hlaePath: 'C:/y/hlae.exe', driveCount: 1 };
    for (const captureMode of ['frame_sequence', 'direct_to_video', 'obs']) {
      const wide = captureFieldProblems({ ...ok, captureMode, width: 853, height: 480 });
      expect(wide.width).toMatch(/even.*852 or 854/);
      expect(wide.height).toBe('');
      const tall = captureFieldProblems({ ...ok, captureMode, width: 1366, height: 767 });
      expect(tall.width).toBe('');
      expect(tall.height).toMatch(/even.*766 or 768/);
      // 1 is what typing 1920 starts with, and 0 is no size.
      expect(captureFieldProblems({ ...ok, captureMode, width: 1, height: 480 }).width).toBe('Must be even: use 2.');
    }
  });
  it('lets AGR mode, which records no picture, have an odd size', () => {
    const p = captureFieldProblems({ captureMode: 'agr', agrFps: 30, width: 853, height: 767 });
    expect([p.width, p.height]).toEqual(['', '']);
    expect(hasOddSize({ captureMode: 'agr', width: 853, height: 767 })).toBe(false);
    expect(hasOddSize({ captureMode: 'obs', width: 854, height: 767 })).toBe(true);
    expect(hasOddSize({ captureMode: 'obs', width: 854, height: 768 })).toBe(false);
  });
  it('flags nothing when all are set', () => {
    const p = captureFieldProblems({ hlPath: 'C:/x/hl.exe', hlaePath: 'C:/y/hlae.exe', driveCount: 1, width: 1920, height: 1080 });
    expect(p).toEqual({ hl: '', hlae: '', drive: '', agr: '', width: '', height: '' });
  });
});
