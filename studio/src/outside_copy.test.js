import { describe, it, expect } from 'vitest';
import { WORSE } from './better_copy.js';
import { noticeWords } from './better_copy_notice.js';
import { betterOutside } from './outside_copy.js';
import { pathKey } from './path_display.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const BYTES = 200_000_000;
const TICKRATE = 100;
const damage = { read_up_to_secs: 700, bytes_unread: 9_000_000, reason: 'a gap' };
const cutOff = { read_up_to_secs: 700, bytes_unread: 500, reason: 'the file was cut off before its end' };
/** A demo of the project, 1000 s long unless `extra` says otherwise. */
const own = (name, extra = {}) => demoOf(name, [1, 2], { file_key: `${BYTES}-a`, tickrate: TICKRATE, playback_frames: 100_000, ...extra });
const scan = (extra = {}) => ({ lengthSecs: 1000, maps: ['dod_anzio'], damaged: false, noCameraData: false, stalls: false, ...extra });
/** The backend's OtherCopy, scanned and 2000 s long unless `extra` says otherwise. */
const copy = (name, extra = {}) => ({
  path: `E:\\old\\${name}.dem`, size: BYTES, lengthSecs: 2000, maps: ['dod_anzio'], scan: scan(), driveGone: false, ...extra,
});
const queued = (paths) => new Set(paths.map(pathKey));
const found = (demo, ...copies) => {
  const answer = betterOutside(demo, copies, queued([demo.path]));
  return answer && [answer.better.path.split('\\').at(-1), answer.worse];
};

describe('a better copy of a demo outside the project (#1584)', () => {
  it('is the whole one of a damaged, cut-off, shorter or repaired copy', () => {
    expect(found(own('stick', { damage }), copy('whole'))).toEqual(['whole.dem', WORSE.DAMAGED]);
    expect(found(own('stick', { damage: cutOff, lost_directory: true }), copy('whole'))).toEqual(['whole.dem', WORSE.CUT_OFF]);
    expect(found(own('short'), copy('whole'))).toEqual(['whole.dem', WORSE.SHORTER]);
    expect(found(own('stick_repaired'), copy('whole', { lengthSecs: 950 }))).toEqual(['whole.dem', WORSE.REPAIRED]);
  });

  it('is none that is no longer, or of a demo that is missing or gives no length', () => {
    expect(found(own('whole'), copy('other', { lengthSecs: 1005 }))).toBeNull();
    expect(found(own('stick_repaired'), copy('short', { lengthSecs: 700 }))).toBeNull();
    // A backup of it under another name.
    expect(found(own('stick_repaired'), copy('backup', { lengthSecs: 1000, scan: null }))).toBeNull();
    expect(found(own('stick_repaired'), copy('whole', { lengthSecs: 1000, scan: null, size: BYTES - 5 }))).toEqual(['whole.dem', WORSE.REPAIRED]);
    expect(found(own('short', { missing: true }), copy('whole'))).toBeNull();
    expect(found(own('short', { playback_frames: 0 }), copy('whole'))).toBeNull();
    expect(found(own('short'), copy('whole', { lengthSecs: null }))).toBeNull();
  });

  it('is none that may hold less than Repair could bring back of a damaged one', () => {
    const stick = own('stick', { damage });
    expect(found(stick, copy('cut', { size: BYTES / 2 }))).toBeNull();
    expect(found(stick, copy('whole', { lengthSecs: 900 }))).toBeNull();
    const repaired = { ...copy('x', { size: BYTES / 2 }), path: 'C:\\demos\\stick_repaired.dem' };
    expect(found(stick, repaired)).toEqual(['stick_repaired.dem', WORSE.DAMAGED]);
  });

  it('is none with a fault of its own', () => {
    const short = own('short');
    expect(found(short, copy('whole', { scan: scan({ damaged: true }) }))).toBeNull();
    expect(found(short, copy('whole', { scan: scan({ noCameraData: true }) }))).toBeNull();
    expect(found(short, copy('whole', { scan: scan({ stalls: true }) }))).toBeNull();
    expect(found(own('short', { no_camera_data: true, stall_stop_secs: 5 }), copy('whole', { scan: scan({ noCameraData: true, stalls: true }) }))).toEqual(['whole.dem', WORSE.SHORTER]);
  });

  it('is one as long without the stall or the missing camera data of this one, once scanned', () => {
    const same = { lengthSecs: 1000 };
    expect(found(own('stalls', { stall_stop_secs: 5 }), copy('whole', same))).toEqual(['whole.dem', WORSE.OTHER]);
    expect(found(own('frozen', { no_camera_data: true }), copy('whole', same))).toEqual(['whole.dem', WORSE.OTHER]);
    expect(found(own('stalls', { stall_stop_secs: 5 }), copy('whole', { ...same, scan: null }))).toBeNull();
    expect(found(own('stalls', { stall_stop_secs: 5 }), copy('cut', { lengthSecs: 900 }))).toBeNull();
    expect(found(own('stalls', { stall_stop_secs: 5 }), copy('too', { ...same, scan: scan({ stalls: true }) }))).toBeNull();
    expect(found(own('frozen', { no_camera_data: true }), copy('too', { ...same, scan: scan({ noCameraData: true }) }))).toBeNull();
    expect(found(own('stalls', { stall_stop_secs: 5 }), copy('x_repaired', same))).toBeNull();
  });

  it('is never the damaged demo that this one was repaired from', () => {
    const source = { ...copy('stick', { scan: null }), path: 'C:\\demos\\stick.dem' };
    expect(found(own('stick_repaired'), source)).toBeNull();
  });

  it('is no repaired copy of a demo that is as long as the whole one', () => {
    expect(found(own('whole'), copy('stick_repaired', { lengthSecs: 1080 }))).toBeNull();
    expect(found(own('short'), copy('stick_repaired'))).toEqual(['stick_repaired.dem', WORSE.SHORTER]);
    expect(found(own('short_repaired'), copy('stick_repaired'))).toEqual(['stick_repaired.dem', WORSE.SHORTER]);
  });

  it('has the same maps, and the original of a Split Maps piece is none', () => {
    const maps = ['maps/DOD_anzio.bsp', 'dod_flash'];
    expect(found(own('short'), copy('whole', { maps: ['dod_flash'] }))).toBeNull();
    expect(found(own('whole_split1_anzio'), copy('whole', { maps }))).toBeNull();
    expect(found(own('whole_split1_anzio', { damage }), copy('whole', { maps }))).toBeNull();
    // A damaged demo's own list ends at its gap.
    expect(found(own('stick', { damage }), copy('whole', { maps }))).toEqual(['whole.dem', WORSE.DAMAGED]);
    expect(found(own('short', { signon_maps: ['dod_anzio', 'dod_flash'] }), copy('whole', { maps }))).toEqual(['whole.dem', WORSE.SHORTER]);
  });

  it('is not one of the project, whose own notice it is', () => {
    const demo = own('short');
    expect(betterOutside(demo, [copy('whole')], queued([demo.path, 'e:/OLD/whole.dem']))).toBeNull();
  });

  it('is one that is there before one on a drive that is not, then a scanned, whole, longer one', () => {
    const short = own('short');
    const away = copy('away', { lengthSecs: 4000, driveGone: true });
    const unscanned = copy('unscanned', { lengthSecs: 3000, scan: null });
    const repaired = copy('x_repaired', { lengthSecs: 2500 });
    const long = copy('long', { lengthSecs: 2100 });
    const all = [away, unscanned, repaired, copy('whole'), long];
    all.forEach((_, i) => expect(found(short, ...all.slice(0, 5 - i))).toEqual([['long.dem', 'whole.dem', 'x_repaired.dem', 'unscanned.dem', 'away.dem'][i], WORSE.SHORTER]));
  });
});

describe('what the notice says of a copy outside the project', () => {
  const words = (demo, other) => noticeWords(demo, betterOutside(demo, [other], new Set()));

  it('that it is not in the project, and when nobody scanned it', () => {
    const stick = own('stick', { damage });
    expect(words(stick, copy('whole'))).toEqual({
      what: 'This copy is damaged after 11:40.', which: "The good one is whole.dem, 33:20, in E:\\old. It isn't in the project.",
    });
    expect(words(stick, copy('whole', { scan: null })).which)
      .toBe("Another copy is whole.dem, 33:20, in E:\\old. It isn't in the project and hasn't been scanned yet, so Switch scans it first.");
  });

  it('that its drive is not connected, and what a repaired copy is', () => {
    expect(words(own('stick_repaired'), copy('whole', { driveGone: true }))).toEqual({
      what: 'This copy is a repaired one, with gaps where the damage was.',
      which: "The good one is whole.dem, 33:20, in E:\\old. It isn't in the project. Its drive isn't connected now.",
    });
  });
});
