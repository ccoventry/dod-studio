import { describe, it, expect } from 'vitest';
import { alreadySentence, cutShortSentence, leftOutSentence, splitDoneToastType, splitPieces } from './split_left_out.js';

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

// A piece an earlier split left is not written again; it is one of the
// split's pieces all the same, and the message names it (#2368).
describe('the pieces already there', () => {
  const piece = (index, name) => ({ index, path: `C:/demos/${name}`, map: 'dod_x', seconds: 600, size_bytes: 1 });

  it('come with the ones written, in map order', () => {
    expect(splitPieces({ written: [piece(1, 'b.dem')], already: [piece(0, 'a.dem')] }).map((w) => w.index)).toEqual([0, 1]);
    expect(splitPieces({ written: [piece(0, 'a.dem')] }).map((w) => w.index)).toEqual([0]);
  });

  it('are named, or nothing is said when there were none', () => {
    expect(alreadySentence([piece(0, 'a.dem')])).toBe('; a.dem was already there from an earlier split');
    expect(alreadySentence([piece(0, 'a.dem'), piece(1, 'b.dem')])).toBe('; a.dem, b.dem were already there from an earlier split');
    expect(alreadySentence([])).toBe('');
    expect(alreadySentence(undefined)).toBe('');
  });
});

// A file cut short under a piece's name makes way for the piece (#2368).
describe('the cut-short files a split wrote again', () => {
  const file = (name, kept = null) => ({ index: 0, path: `C:/demos/${name}`, kept });

  it('are named as in the Recycle Bin, but for one that could not go there', () => {
    expect(cutShortSentence([file('a.dem')])).toBe('; a cut-short a.dem from an earlier split went to the Recycle Bin');
    expect(cutShortSentence([file('a.dem'), file('b.dem')])).toBe('; cut-short files from an earlier split went to the Recycle Bin: a.dem, b.dem');
    expect(cutShortSentence([file('a.dem', 'in use')])).toBe('');
    expect(cutShortSentence(undefined)).toBe('');
  });
});
