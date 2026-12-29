import { describe, it, expect } from 'vitest';
import { gameSizeProblem, sizesInstead } from './game_size_check.js';

// What a 2560x1440 screen lists.
const SIZES = [
  [640, 480], [720, 480], [720, 576], [800, 600], [1024, 768], [1152, 864], [1176, 664], [1280, 720], [1280, 768], [1280, 800],
  [1280, 960], [1280, 1024], [1360, 768], [1366, 768], [1600, 900], [1600, 1024], [1680, 1050], [1920, 1080], [2560, 1440],
];
const problem = (width, height, captureMode = 'frame_sequence', sizes = SIZES) => gameSizeProblem({ captureMode, width, height }, sizes);

describe('gameSizeProblem', () => {
  it('warns of a size the screen does not list, with the nearest it does', () => {
    // The sizes a real game captured at 640x480.
    for (const [w, h] of [[852, 480], [853, 480], [854, 480], [1278, 720]]) {
      expect(problem(w, h)).toContain(`${w}x${h}`);
      expect(problem(w, h)).toContain('640x480');
    }
    expect(problem(1278, 720)).toContain('1280x720');
  });

  it('says nothing of a size the game has, in OBS mode too', () => {
    expect(problem(1280, 720)).toBe('');
    expect(problem(2560, 1440, 'obs')).toBe('');
    expect(problem(854, 480, 'obs')).not.toBe('');
  });

  it('says nothing in AGR mode, or before the sizes are known', () => {
    expect(problem(854, 480, 'agr')).toBe('');
    expect(problem(854, 480, 'frame_sequence', null)).toBe('');
    expect(problem(854, 480, 'frame_sequence', [])).toBe('');
  });
});

describe('sizesInstead', () => {
  it('names sizes of the same shape first, and never the one the game falls back to', () => {
    expect(sizesInstead(SIZES, 854, 480)).toEqual([[1176, 664], [1280, 720]]);
    expect(sizesInstead(SIZES, 960, 540)).toEqual([[1176, 664], [1280, 720]]);
    expect(sizesInstead(SIZES, 1278, 720)[0]).toEqual([1280, 720]);
    expect(sizesInstead(SIZES, 1000, 750)[0]).toEqual([1024, 768]);
    expect(sizesInstead([[640, 480], [800, 600]], 854, 480)).toEqual([[800, 600]]);
  });

  it('leaves the suggestion out when nothing is left to suggest', () => {
    expect(problem(854, 480, 'frame_sequence', [[640, 480]])).toMatch(/instead\.$/);
  });
});
