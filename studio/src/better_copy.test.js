import { describe, it, expect } from 'vitest';
import { WORSE, betterCopyOf } from './better_copy.js';
import { noticeWords } from './better_copy_notice.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const damage = { read_up_to_secs: 700, bytes_unread: 9_000_000, reason: 'a gap' };
const BYTES = 200_000_000;
const whole = (extra = {}) => demoOf('whole', [1, 2, 3], { file_key: `${BYTES}-a`, ...extra });
const stick = (ks = [1, 2], extra = {}) => demoOf('stick', ks, { file_key: `${BYTES}-b`, playback_frames: 40000, damage, ...extra });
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
    expect(found(stick(), demoOf('cut', [1, 2], { file_key: `${BYTES}-c`, playback_frames: 50000 }), whole())).toEqual(['whole.dem', WORSE.DAMAGED]);
  });

  it('is found by the file\'s size and start for one damaged before its first highlight', () => {
    expect(found(stick([], { file_key: `${BYTES}-a` }), whole())).toEqual(['whole.dem', WORSE.DAMAGED]);
    expect(found(stick([]), whole())).toBeNull();
  });

  it('says a cut-off copy is one, but not of one that holds more after a gap', () => {
    const cutOff = { read_up_to_secs: 700, bytes_unread: 500, reason: 'the file was cut off before its end' };
    expect(found(stick([1, 2], { lost_directory: true, damage: cutOff, file_key: '90000000-b' }), whole())).toEqual(['whole.dem', WORSE.CUT_OFF]);
    expect(found(stick([1, 2], { lost_directory: true }), whole())).toEqual(['whole.dem', WORSE.DAMAGED]);
  });

  it('is none that may hold less than Repair could bring back of a damaged one', () => {
    expect(found(stick(), whole({ file_key: '60000000-c', playback_frames: 41000 }))).toBeNull();
    // Its own whole repaired copy lost only the gap; a piece of that is one map of it.
    const repaired = demoOf('stick_repaired', [1, 2], { file_key: '150000000-d', signon_maps: ['dod_anzio', 'dod_flash'] });
    const piece = demoOf('stick_repaired_split1_anzio', [1, 2], { file_key: '80000000-e' });
    expect(found(stick(), repaired, piece)).toEqual(['stick_repaired.dem', WORSE.DAMAGED]);
    expect(found(stick(), piece)).toBeNull();
    ['stick_split1_anzio_repaired', 'stick_repaired_split1_anzio_repaired'].forEach((name) => {
      expect(found(stick(), demoOf(name, [1, 2], { file_key: '80000000-f' }))).toBeNull();
    });
  });

  it('is the whole one beside a repaired copy, which a repair made a little longer', () => {
    const repaired = demoOf('stick_repaired', [1, 2], { playback_frames: 104000 });
    expect(found(repaired, whole())).toEqual(['whole.dem', WORSE.REPAIRED]);
    expect(found(repaired, whole({ playback_frames: 80000 }))).toBeNull();
    expect(found(repaired, whole({ signon_maps: ['dod_flash'] }))).toBeNull();
    // The demo it was repaired from needed the repair.
    expect(found(repaired, demoOf('stick', [1, 2, 3]))).toBeNull();
  });

  it('is none where nothing but the files\' age tells them apart', () => {
    expect(found(whole(), demoOf('older', [1, 2, 3], { modified_unix_secs: 1 }))).toBeNull();
    expect(found(whole({ stall_stop_secs: 500 }), demoOf('older', [1, 2, 3]))).toEqual(['older.dem', WORSE.OTHER]);
    expect(found(whole({ no_camera_data: true }), demoOf('older', [1, 2, 3]))).toEqual(['older.dem', WORSE.OTHER]);
    const stuckClock = whole();
    stuckClock.streaks.forEach((s) => { s.kills = s.kills.map(([tick, , weapon]) => [tick, 0, weapon]); });
    expect(found(stuckClock, demoOf('older', [1, 2, 3]))).toEqual(['older.dem', WORSE.OTHER]);
  });

  it('is none that may itself be the damaged one, has a fault this one lacks, or an older version scanned', () => {
    const short = stick([1, 2], { damage: null });
    expect(found({ ...short, file_key: `${BYTES}-a`, file_tail: 'x' }, whole({ file_tail: 'y' }))).toBeNull();
    expect(found(short, whole({ no_camera_data: true }))).toBeNull();
    expect(found(short, whole({ highlights_version: 1 }))).toBeNull();
    expect(found(stick([], { file_key: `${BYTES}-a` }), whole({ streaks: [], highlights_version: 1 }))).toBeNull();
    expect(found(stick([], { file_key: `${BYTES}-a` }), whole({ streaks: [] }))).toEqual(['whole.dem', WORSE.DAMAGED]);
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

  it('says what a repaired copy is', () => {
    expect(words(demoOf('stick_repaired', [1, 2], { playback_frames: 104000 }), whole()).what).toBe('This copy is a repaired one, with gaps where the damage was.');
  });

  it('says damage at the very start without a time', () => {
    const none = stick([], { file_key: `${BYTES}-a`, damage: { ...damage, read_up_to_secs: 0.4 } });
    expect(words(none, whole()).what).toBe('This copy is damaged from its start.');
  });

  it('says which part of a half it means, and that the other one is repaired', () => {
    const repaired = demoOf('whole_repaired', [1, 2, 3], { playback_frames: null });
    const { what } = words(stick([1, 2], { damage: null }), whole(), 'stick.dem');
    expect(what).toBe('You have a longer copy of stick.dem.');
    expect(noticeWords(stick(), { better: repaired, worse: WORSE.DAMAGED, repaired: true }).which).toBe('The repaired one is whole_repaired.dem, in C:\\demos');
  });
});
