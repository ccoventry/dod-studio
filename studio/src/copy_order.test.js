// A repaired copy beside the whole demo: which one a project keeps (#1590).
import { describe, it, expect } from 'vitest';
import { givesWayToWhole } from './copy_order.js';
import { findCoveredDemos } from './covered_demos.js';
import { findSameHighlights } from './same_highlight.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const leaving = (demos, options) => findCoveredDemos(demos, options).map((p) => p.demo.name);
const keptIn = (demos, from) => findSameHighlights(demos).repeats.get(from.streaks[0])?.keptDemo.name;
// A repair adds frames of its own: ci_fixture.dem with one gap repaired has
// 146,408 frames, and 141,213 before it was damaged.
const repaired = (ks = [1, 2], extra = {}) => demoOf('match_repaired', ks, { playback_frames: 146408, modified_unix_secs: 1, ...extra });
const whole = (ks = [1, 2], extra = {}) => demoOf('from-the-server', ks, { playback_frames: 141213, ...extra });

describe('a repaired copy beside the whole demo', () => {
  it('is the one that leaves, though it has more frames and is older', () => {
    expect(leaving([repaired(), whole()])).toEqual(['match_repaired.dem']);
    const [r, w] = [repaired(), whole()];
    expect(leaving([r, w], { added: new Set([w]) })).toEqual(['match_repaired.dem']);
    expect(leaving([r, w], { added: new Set([r]) })).toEqual(['match_repaired.dem']);
  });

  it('leaves its highlights to the whole one, its marks counting for less', () => {
    const [r, w] = [repaired(), whole()];
    r.streaks[0].curation = 'Keep';
    expect(keptIn([r, w], r)).toBe('from-the-server.dem');
    expect(findSameHighlights([r, w]).answeredElsewhere.get(w.streaks[0])).toMatchObject({ demo: r, curation: 'Keep' });
  });

  it('is told by every name a repair or a split of one gives', () => {
    const w = whole();
    ['match_repaired', 'match_repaired-2', 'match_repaired-1000', 'match_repaired_split1_anzio', 'match_repaired-2_split1_anzio',
      'match_repaired_dod_anzio_1', 'match_repaired (2)', 'Match_Repaired_split1_anzio (2)'].forEach((name) => {
      expect(givesWayToWhole(demoOf(name, [1]), [w]), name).toBe(true);
    });
    ['match', 'match_repaired-1', 'match_repaired-02', 'match_repairedx', 'repaired'].forEach((name) => {
      expect(givesWayToWhole(demoOf(name, [1]), [w]), name).toBe(false);
    });
  });

  it('leaves as a Split Maps piece too, also while the damaged demo it came from is there', () => {
    const damaged = demoOf('match', [1], { signon_maps: ['dod_anzio', 'dod_orange'], playback_frames: 60000, damage: { after_secs: 300, bytes_unread: 5000000 } });
    const piece = demoOf('match_repaired_split1_anzio', [1, 2], { playback_frames: 146408 });
    expect(leaving([piece, whole()])).toEqual(['match_repaired_split1_anzio.dem']);
    expect(leaving([damaged, piece, whole()])).toEqual(['match_repaired_split1_anzio.dem']);
    expect(leaving([damaged, piece])).toEqual([]);
  });

  it('stays when it has a highlight the other lacks, or is much longer', () => {
    expect(leaving([repaired([1, 2, 3]), whole()])).toEqual(['from-the-server.dem']);
    expect(leaving([repaired(), whole([1, 2], { playback_frames: 100000 })])).toEqual(['from-the-server.dem']);
  });

  it('is kept over a copy that is no better: damaged, gone, repaired too, or stopping partway', () => {
    const others = [
      whole([1, 2], { damage: { after_secs: 900, bytes_unread: 20 } }), whole([1, 2], { missing: true }), whole([1, 2], { no_camera_data: true }),
      whole([1, 2], { stall_stop_secs: 500 }), demoOf('other_repaired', [1, 2]),
    ];
    others.forEach((o) => expect(givesWayToWhole(repaired(), [o])).toBe(false));
  });

  it('is kept over the demo it was repaired from, which a scan can read as undamaged', () => {
    const from = demoOf('match', [1, 2], { playback_frames: 141213 });
    expect(givesWayToWhole(repaired(), [from])).toBe(false);
    expect(leaving([from, repaired()])).toEqual(['match.dem']);
  });

  it('is told from the demo it was repaired from by the folder too: a stick\'s copy has the whole demo\'s name', () => {
    const w = whole([1, 2], { path: 'C:\\dod\\match.dem', name: 'whole' });
    const r = repaired([1, 2], { path: 'E:\\stick\\match_repaired.dem', name: 'repaired' });
    const damaged = demoOf('match', [1], { path: 'E:\\stick\\match.dem', name: 'damaged', playback_frames: 60000, damage: { after_secs: 300, bytes_unread: 5000000 } });
    expect(leaving([w, r])).toEqual(['repaired']);
    expect(leaving([w, r], { added: new Set([w]) })).toEqual(['repaired']);
    expect(leaving([w, r, damaged])).toEqual(['repaired']);
    expect(givesWayToWhole(r, [{ ...w, path: 'e:/STICK/Match.dem' }])).toBe(false);
  });

  it('does not give way to the demo that the piece it repairs was split from', () => {
    const r = demoOf('match_split1_anzio_repaired', [1]);
    expect(givesWayToWhole(r, [demoOf('match', [1])])).toBe(false);
    expect(givesWayToWhole(r, [demoOf('mat', [1])])).toBe(true);
    expect(givesWayToWhole(demoOf('match_dod_anzio_1_repaired', [1]), [demoOf('match', [1])])).toBe(false);
  });

  it('gives way to a demo whose name only starts like its own', () => {
    expect(leaving([demoOf('match', [1, 2]), demoOf('match_usb_repaired', [1, 2], { playback_frames: 105000 })])).toEqual(['match_usb_repaired.dem']);
  });

  it('leaves its pieces to a whole demo of several maps, of its name in another folder', () => {
    const maps = { signon_maps: ['dod_anzio', 'dod_orange'] };
    const w = demoOf('match', [1, 2], { ...maps, path: 'C:\\dod\\match.dem', name: 'whole', playback_frames: 200000 });
    const pieceIn = (n, map, ks) => demoOf(`match_repaired_split${n}_${map}`, ks, { path: `E:\\stick\\match_repaired_split${n}_${map}.dem`, map_name: `dod_${map}`, signon_maps: [`dod_${map}`], playback_frames: 105000 });
    const left = leaving([w, pieceIn(1, 'anzio', [1, 2]), pieceIn(2, 'orange', [7])]);
    expect(left).toEqual(['match_repaired_split1_anzio.dem']);
  });

  it('is kept over a short cut, whatever the cut\'s order was to its own work or its piece', () => {
    const short = () => demoOf('short', [1], { playback_frames: 20000 });
    const r = repaired([1], { modified_unix_secs: 1700000000 });
    Object.assign(r.streaks[0], { curation: 'Keep', selected: true, status: 'Captured' });
    const s = short();
    expect(keptIn([r, s], s)).toBe('match_repaired.dem');
    const stalled = demoOf('match', [1, 2], { signon_maps: ['dod_anzio', 'dod_orange'], playback_frames: 200000, stall_stop_secs: 500 });
    const pieces = [demoOf('match_repaired_split1_anzio', [1, 2], { playback_frames: 120000 }),
      demoOf('match_repaired_split2_orange', [7], { playback_frames: 90000, map_name: 'dod_orange', signon_maps: ['dod_orange'] })];
    expect(leaving([stalled, ...pieces, short()]).sort()).toEqual(['match.dem', 'short.dem']);
  });

  it('is kept when it is longer by more than its repair can have added', () => {
    const long = (frames) => [repaired([1, 2], { playback_frames: 500000 }), whole([1, 2], { playback_frames: frames })];
    expect(leaving(long(481000))).toEqual(['match_repaired.dem']);
    expect(leaving(long(455000))).toEqual(['from-the-server.dem']);
    expect(givesWayToWhole(repaired([1], { playback_frames: 100000 }), [whole([1], { playback_frames: 91000 })])).toBe(true);
    expect(givesWayToWhole(repaired([1], { playback_frames: 100000 }), [whole([1], { playback_frames: 89000 })])).toBe(false);
  });

  it('keeps its piece\'s place when the whole one\'s file is gone, and loses it per highlight when it is there', () => {
    const source = demoOf('match_repaired', [1, 2], { signon_maps: ['dod_anzio', 'dod_orange'], playback_frames: 200000 });
    const piece = demoOf('match_repaired_split1_anzio', [1, 2], { playback_frames: 141000 });
    const w = whole();
    expect(leaving([piece, w], { gone: new Set([w]) })).toEqual(['from-the-server.dem']);
    expect(keptIn([source, piece, w], piece)).toBe('from-the-server.dem');
    const [s2, p2] = [demoOf('match_repaired', [1, 2], { signon_maps: ['dod_anzio', 'dod_orange'], playback_frames: 200000 }), demoOf('match_repaired_split1_anzio', [1, 2], { playback_frames: 141000 })];
    expect(keptIn([s2, p2], s2)).toBe('match_repaired_split1_anzio.dem');
  });
});

describe('a copy whose kill clock is stuck (#1590)', () => {
  // Older, longer and with no fault its scan names.
  const stuck = () => {
    const demo = demoOf('stuck', [1, 2], { playback_frames: 200000, modified_unix_secs: 1 });
    demo.streaks.forEach((s) => s.kills.forEach((k) => { k[1] = 0.0009; }));
    return demo;
  };

  it('is the one that leaves beside one whose clock runs, whichever was there first', () => {
    const [bad, good] = [stuck(), demoOf('good', [1, 2])];
    expect(leaving([bad, good])).toEqual(['stuck.dem']);
    expect(leaving([bad, good], { added: new Set([good]) })).toEqual(['stuck.dem']);
    expect(leaving([bad, good], { added: new Set([bad]) })).toEqual(['stuck.dem']);
    expect(keptIn([bad, good], bad)).toBe('good.dem');
  });

  it('never stands in for one whose clock runs, but both stay when it has more', () => {
    const more = stuck();
    more.streaks.push(demoOf('x', [3]).streaks[0]);
    more.streaks[2].kills.forEach((k) => { k[1] = 0.0009; });
    expect(leaving([more, demoOf('good', [1, 2])])).toEqual([]);
  });
});

describe('a demo with a connection stall (#2297)', () => {
  it('is still the longer copy beside a short cut from before the stall', () => {
    const full = demoOf('full', [1, 2], { playback_frames: 200000, stall_stop_secs: 500 });
    const cut = demoOf('cut', [1, 2], { playback_frames: 60000, modified_unix_secs: 1 });
    expect(leaving([full, cut])).toEqual(['cut.dem']);
    expect(keptIn([full, cut], cut)).toBe('full.dem');
  });

  it('leaves for its repaired copy of the same length', () => {
    const m = demoOf('m', [1, 2], { stall_stop_secs: 500, modified_unix_secs: 1 });
    const repaired = demoOf('m_repaired', [1, 2], { modified_unix_secs: 2 });
    expect(leaving([m, repaired])).toEqual(['m.dem']);
    expect(keptIn([m, repaired], m)).toBe('m_repaired.dem');
  });
});
