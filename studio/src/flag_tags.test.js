import { describe, it, expect } from 'vitest';
import { flagTagCounts } from './flag_tags.js';

const streak = (flag_tags, extra = {}) => ({ flag_tags, start_index: 0, end_index: flag_tags.length - 1, ...extra });

describe('flagTagCounts', () => {
  it('counts each tag over the whole highlight, in a fixed order', () => {
    const s = streak([['cleared_flag'], [], ['cap_out', 'cleared_flag']]);
    expect(flagTagCounts(s)).toEqual([['cap_out', 1], ['cleared_flag', 2]]);
  });

  it('keeps both tags of a kill that stopped a capture of the last flag', () => {
    expect(flagTagCounts(streak([['saved_last_flag', 'cleared_flag']]))).toEqual([['saved_last_flag', 1], ['cleared_flag', 1]]);
  });

  it('counts only the Kill Range', () => {
    const s = streak([['cap_out'], [], ['cleared_flag']], { start_index: 1, end_index: 2 });
    expect(flagTagCounts(s)).toEqual([['cleared_flag', 1]]);
  });

  it('leaves out a tag from another version', () => {
    expect(flagTagCounts(streak([['while_capping'], ['saved_last_flag', 'flag_defence']]))).toEqual([['saved_last_flag', 1]]);
  });

  it('is empty for a highlight scanned before the tags were kept, or with none', () => {
    expect(flagTagCounts({ kills: [] })).toEqual([]);
    expect(flagTagCounts(streak([[], []]))).toEqual([]);
    expect(flagTagCounts(null)).toEqual([]);
  });
});
