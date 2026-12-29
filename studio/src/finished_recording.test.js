import { describe, it, expect } from 'vitest';
import { recordsFinished, wasRecordedFinished } from './finished_recording.js';

const setup = (...commands) => ({ mode: 'direct_to_video', codec: 'hevc_nvenc', commands });

describe('recordsFinished (#1863)', () => {
  it('is true only for the NVENC codec in Video mode', () => {
    expect(recordsFinished(setup())).toBe(true);
    expect(recordsFinished({ ...setup(), codec: 'utvideo' })).toBe(false);
    expect(recordsFinished({ ...setup(), mode: 'frame_sequence' })).toBe(false);
  });

  it('is false once a command turns on a layer or turns the sound off', () => {
    for (const line of [
      'mirv_movie_separate_hud 1',
      'cl_minimap 0; MIRV_movie_splitstreams "3"',
      'mirv_movie_export_sound 0',
      'mirv_movie_export_sound "0"; echo hi',
      'mirv_movie_depthdump 1',
      '// an old line; mirv_movie_separate_hud 1',
      'mirv_movie_stereomode 1',
      'mirv_movie_separate_hud -1',
      'mirv_movie_separate_hud .5//wide',
      'mirv_movie_export_sound 0//off',
    ]) expect(recordsFinished(setup('r_drawviewmodel 1', line)), line).toBe(false);
  });

  it('stays true for a layer left off, only named, or in a comment', () => {
    for (const line of [
      'mirv_movie_separate_hud 0',
      'mirv_movie_separate_hud 0; cl_minimap 1',
      'mirv_movie_splitstreams',
      'mirv_movie_export_sound 1',
      '// mirv_movie_separate_hud 1',
      'echo mirv_movie_splitstreams 3',
      'bind k "echo hi; mirv_movie_separate_hud 1"',
      'mirv_movie_separate_hud 0//off',
      'mirv_movie_separate_hud on',
    ]) expect(recordsFinished(setup(line)), line).toBe(true);
  });
});

describe('wasRecordedFinished', () => {
  it('goes by the codec the take recorded', () => {
    expect(wasRecordedFinished({ codec: 'hevc_nvenc' })).toBe(true);
    expect(wasRecordedFinished({ codec: 'utvideo' })).toBe(false);
    expect(wasRecordedFinished(null)).toBe(false);
  });
});
