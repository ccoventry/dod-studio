import { describe, it, expect } from 'vitest';
import { WORSE, betterCopyOf } from './better_copy.js';
import { noticeWords } from './better_copy_notice.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const damage = { read_up_to_secs: 700, bytes_unread: 9_000_000, reason: 'a gap' };
const whole = (extra = {}) => demoOf('whole', [1, 2, 3], extra);
const stick = (ks = [1, 2], extra = {}) => demoOf('stick', ks, { playback_frames: 40000, damage, ...extra });
const found = (demo, ...others) => {
  const answer = betterCopyOf(demo, [demo, ...others]);
  return answer && [answer.better.name, answer.worse];
};

describe('a better copy of a demo in the project (#1584)', () => {
  it('is the whole one beside a damaged copy, which stays as Repair may bring more back', () => {
    expect(found(stick(), whole())).toEqual(['whole.dem', WORSE.DAMAGED]);
    expect(found(whole(), stick())).toBeNull();
  });

  it('is the longer one beside a shorter', () => {
    expect(found(stick([1, 2], { damage: null }), whole())).toEqual(['whole.dem', WORSE.SHORTER]);
  });

  it('is named the best of several', () => {
    expect(found(stick(), demoOf('cut', [1, 2], { playback_frames: 50000 }), whole())).toEqual(['whole.dem', WORSE.DAMAGED]);
  });

  it('is found by the file\'s size and start for one damaged before its first highlight', () => {
    expect(found(stick([], { file_key: 'key-whole' }), whole())).toEqual(['whole.dem', WORSE.DAMAGED]);
    expect(found(stick([]), whole())).toBeNull();
  });

  it('says a cut-off copy is one', () => {
    expect(found(stick([1, 2], { lost_directory: true }), whole())).toEqual(['whole.dem', WORSE.CUT_OFF]);
  });

  it('is none that lacks a highlight, is damaged, missing or shorter, or is of another recording', () => {
    expect(found(stick([1, 2, 4]), whole())).toBeNull();
    expect(found(stick(), whole({ damage }))).toBeNull();
    expect(found(stick(), whole({ missing: true }))).toBeNull();
    expect(found(stick(), whole({ playback_frames: 30000 }))).toBeNull();
    expect(found(stick(), whole({ is_pov: false, recorder_id: null }))).toBeNull();
    expect(found(stick(), whole({ map_name: 'dod_flash' }))).toBeNull();
  });

  it('must have every map of one that recorded several', () => {
    const two = { signon_maps: ['dod_anzio', 'dod_flash'] };
    expect(found(stick([1, 2], two), whole())).toBeNull();
    expect(found(stick([1, 2], two), whole(two))).toEqual(['whole.dem', WORSE.DAMAGED]);
  });
});

describe('what the notice says', () => {
  const words = (demo, better, part) => noticeWords(demo, betterCopyOf(demo, [demo, better]), part);

  it('names the damage, then the good copy, its length and folder', () => {
    expect(words(stick(), whole({ tickrate: 100, playback_frames: 147000 }))).toEqual({
      what: 'This copy is damaged after 11:40.', which: 'The good one is whole.dem, 24:30, in C:\\demos',
    });
  });

  it('says which part of a half it means, and that the other one is repaired', () => {
    const repaired = demoOf('whole_repaired', [1, 2, 3], { playback_frames: null });
    const { what } = words(stick([1, 2], { damage: null }), whole(), 'stick.dem');
    expect(what).toBe('You have a longer copy of stick.dem.');
    expect(noticeWords(stick(), { better: repaired, worse: WORSE.DAMAGED, repaired: true }).which).toBe('The repaired one is whole_repaired.dem, in C:\\demos');
  });
});
