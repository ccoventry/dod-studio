import { describe, it, expect } from 'vitest';
import { leftOutSentence, splitDoneToastType } from './split_left_out.js';

// A Split now's maps left out as under a minute are named (#2368).
describe('the maps a split left out', () => {
  it('says nothing when the split wrote every map', () => {
    expect(leftOutSentence([], 'a.dem')).toBe('');
    expect(leftOutSentence(undefined, 'a.dem')).toBe('');
    expect(splitDoneToastType([])).toBe('success');
  });

  it('names each one with its length and the demo it is still in', () => {
    expect(leftOutSentence([{ index: 1, map: 'dod_anzio', seconds: 12.34 }], 'a.dem'))
      .toBe('. Left out 1 map under a minute, still in a.dem: dod_anzio (12.3 s).');
    expect(leftOutSentence([{ index: 1, map: 'dod_anzio', seconds: 7 }, { index: 2, map: 'dod_flash', seconds: 3 }], 'a.dem'))
      .toBe('. Left out 2 maps under a minute, still in a.dem: dod_anzio (7.0 s), dod_flash (3.0 s).');
    expect(splitDoneToastType([{ index: 1, map: 'dod_anzio', seconds: 7 }])).toBe('warning');
  });
});
