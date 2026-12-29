import { describe, it, expect } from 'vitest';
import { gameSizeProblem, nearestSizes } from './game_size_check.js';

const SIZES = [[640, 480], [800, 600], [1280, 720], [1920, 1080], [2560, 1440]];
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

describe('nearestSizes', () => {
  it('puts the nearest first', () => {
    expect(nearestSizes(SIZES, 1300, 700)).toEqual([[1280, 720], [800, 600]]);
  });
});
