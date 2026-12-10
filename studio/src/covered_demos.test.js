import { describe, it, expect } from 'vitest';
import { copyHolders, demosWithCopies, findCoveredDemos, piecesOf } from './covered_demos.js';
import { HIGHLIGHTS_VERSION } from './scan_version.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const leaving = (demos, options) => findCoveredDemos(demos, options).map((p) => p.demo.name);
const original = (ks = [1, 2], extra = {}) => demoOf('match', ks, { signon_maps: ['dod_anzio', 'dod_flash'], playback_frames: 200000, ...extra });
const piece = (ks = [1, 2], extra = {}) => demoOf('match_split1_anzio', ks, extra);
const piece2 = (extra = {}) => demoOf('match_split2_flash', [7, 8], { map_name: 'dod_flash', signon_maps: ['dod_flash'], ...extra });

describe('findCoveredDemos', () => {
  it('lets the original go when its Split Maps pieces have every map and highlight', () => {
    const [o, p] = [original(), piece()];
    const [plan] = findCoveredDemos([o, p, piece2()]);
    expect(plan.demo).toBe(o);
    expect(plan.keepers).toEqual([p]);
    expect(plan.moves).toEqual([0, 1].map((i) => ({ from: o.streaks[i], to: p.streaks[i], keeper: p, at: 0 })));
  });

  it('keeps an original with a highlight no piece has, and the piece too when it has one of its own', () => {
    expect(leaving([original([1, 2, 3]), piece()])).toEqual(['match_split1_anzio.dem']);
    expect(leaving([original([1, 2, 3]), piece([1, 2, 4])])).toEqual([]);
  });

  describe('an original that recorded more than one map', () => {
    it('stays while a later map has no piece here, and so does its first piece', () => {
      const [o, p] = [original(), piece()];
      expect(leaving([o, p])).toEqual([]);
      expect(leaving([o, p], { added: new Set([p]) })).toEqual([]);
      expect(leaving([o, p], { added: new Set([o]) })).toEqual([]);
      const three = original([1, 2], { signon_maps: ['dod_anzio', 'dod_flash', 'dod_kalt'] });
      expect(leaving([three, p, piece2()])).toEqual([]);
    });

    it('a piece that is gone, damaged, another recorder\'s or of another map number holds no later map', () => {
      const gone = piece2();
      expect(leaving([original(), piece(), gone], { gone: new Set([gone]) })).toEqual([]);
      expect(leaving([original(), piece(), piece2({ damage: {} })])).toEqual([]);
      expect(leaving([original(), piece(), piece2({ recorder_id: '76561197960265729' })])).toEqual([]);
      const twice = original([1, 2], { signon_maps: ['dod_anzio', 'dod_flash', 'dod_flash'] });
      expect(leaving([twice, piece(), piece2()])).toEqual([]);
      const third = demoOf('match_split3_flash', [9], { map_name: 'dod_flash', signon_maps: ['dod_flash'] });
      expect(leaving([twice, piece(), piece2(), third])).toEqual(['match.dem']);
    });

    it('a piece scanned by an older version, or with no highlights, still holds its map', () => {
      expect(leaving([original(), piece(), piece2({ highlights_version: HIGHLIGHTS_VERSION - 1, streaks: [] })])).toEqual(['match.dem']);
    });

    it('a later map\'s piece that is itself leaving holds nothing', () => {
      const better = demoOf('resaved', [7, 8, 9], { map_name: 'dod_flash', signon_maps: ['dod_flash'], playback_frames: 300000 });
      expect(leaving([original(), piece(), piece2(), better])).toEqual(['match_split2_flash.dem']);
    });

    it('goes when a whole copy of the recording stays, not when that one is cut short in the last map', () => {
      const resaved = (extra) => original([1, 2], { path: 'C:\\demos\\a-resaved.dem', name: 'a-resaved.dem', file_key: 'k2', ...extra });
      const added = resaved({ playback_frames: 199999 });
      expect(leaving([original(), added], { added: new Set([added]) })).toEqual(['a-resaved.dem']);
      const cutShort = resaved({ playback_frames: 199000, no_camera_data: false });
      expect(leaving([original(), cutShort], { mayLeave: (d) => d !== cutShort })).toEqual([]);
      // In the same length tier the older file is the better one, though it is the cut one.
      const older = resaved({ playback_frames: 199000, modified_unix_secs: 1600000000 });
      expect(leaving([original(), older])).toEqual([]);
      const oneMap = resaved({ signon_maps: ['dod_anzio'], playback_frames: 400000 });
      expect(leaving([original(), oneMap])).toEqual([]);
    });

    it('of two whole copies beside the first piece only one is kept', () => {
      const second = original([1, 2], { path: 'D:\\other\\match.dem', name: 'second', file_key: 'k2' });
      expect(leaving([original(), second, piece()])).toEqual(['second']);
    });
  });

  it('moves a highlight to the better of two staying demos that hold it', () => {
    const [better, worse] = [demoOf('better', [1, 2, 5], { playback_frames: 300000 }), demoOf('worse', [1, 3, 6], { playback_frames: 200000 })];
    const small = demoOf('small', [1], { playback_frames: 50000 });
    for (const demos of [[better, worse, small], [worse, better, small]]) {
      const [plan] = findCoveredDemos(demos);
      expect(plan).toMatchObject({ demo: small, keepers: [better] });
    }
  });

  it('lets a demo go whose highlights are spread over several that stay', () => {
    const [a, b] = [demoOf('a', [1, 2, 5]), demoOf('b', [3, 4, 6])];
    const all = demoOf('all', [1, 3], { playback_frames: 50000 });
    const [plan] = findCoveredDemos([all, a, b]);
    expect(plan.demo).toBe(all);
    expect(plan.keepers).toEqual([a, b]);
  });

  it('never takes a POV and an HLTV recording, or two recorders\' demos, as copies', () => {
    expect(leaving([demoOf('pov', [1, 2]), demoOf('hltv', [1, 2], { is_pov: false, recorder_id: undefined })])).toEqual([]);
    expect(leaving([demoOf('me', [1, 2]), demoOf('you', [1, 2], { recorder_id: '76561197960265729' })])).toEqual([]);
  });

  it('keeps one of copies that cover each other, whatever order they are in', () => {
    const copies = ['a', 'b', 'c', 'd'].map((n) => demoOf(n, [1, 2]));
    expect(leaving(copies).sort()).toEqual(['b.dem', 'c.dem', 'd.dem']);
    expect(leaving([...copies].reverse()).sort()).toEqual(['b.dem', 'c.dem', 'd.dem']);
  });

  it('keeps the top of a chain and moves every link\'s work straight to it', () => {
    const [a, b, c] = [demoOf('a', [1, 2, 3], { playback_frames: 300000 }), demoOf('b', [1, 2], { playback_frames: 200000 }), demoOf('c', [1])];
    const plans = findCoveredDemos([c, b, a]);
    expect(plans.map((p) => p.demo.name)).toEqual(['b.dem', 'c.dem']);
    expect(plans.every((p) => p.keepers.length === 1 && p.keepers[0] === a)).toBe(true);
  });

  it('keeps the middle of a chain when the top can\'t be told to hold the last link', () => {
    // A one-kill cut is told only by exact times (same_highlight.js): the
    // middle has them, the top is a hundredth off.
    const oneKill = (demo) => {
      const [s] = demo.streaks;
      return { ...demo, streaks: [{ ...s, kills: s.kills.slice(0, 1), victims: s.victims.slice(0, 1), viewdemo_times: [1], kill_count: 1, end_index: 0 }] };
    };
    const top = demoOf('top', [1, 2, 3], { playback_frames: 300000 });
    top.streaks.forEach((s) => s.kills.forEach((k) => { k[1] += 0.01; }));
    const middle = demoOf('middle', [1, 2], { playback_frames: 200000 });
    const last = oneKill(demoOf('last', [1], { playback_frames: 900 }));
    expect(leaving([middle, top])).toEqual(['middle.dem']);
    expect(leaving([last, top])).toEqual([]);
    const [plan, ...others] = findCoveredDemos([top, middle, last]);
    expect(others).toEqual([]);
    expect(plan).toMatchObject({ demo: last, keepers: [middle] });
  });

  it('every highlight of every demo that leaves is in one that stays (all small sets)', () => {
    const subsets = [[1], [2], [3], [1, 2], [1, 3], [2, 3], [1, 2, 3]];
    const lengths = [100000, 150000];
    let checked = 0;
    subsets.forEach((x) => subsets.forEach((y) => subsets.forEach((z) => lengths.forEach((len) => ['', 'x', 'y', 'z'].forEach((broken) => {
      const damage = (n) => (n === broken ? { damage: { kind: 'cut' } } : {});
      const demos = [demoOf('x', x, { playback_frames: len, ...damage('x') }), demoOf('y', y, damage('y')), demoOf('z', z, damage('z'))];
      const gone = new Set(len === 100000 ? [demos[0]] : []);
      const plans = findCoveredDemos(demos, { gone });
      const staying = new Set(demos.filter((d) => !plans.some((p) => p.demo === d)));
      const has = (ds) => new Set(ds.flatMap((d) => d.streaks.map((s) => s.victims[0])));
      expect(has([...staying])).toEqual(has(demos));
      plans.forEach((p) => p.moves.forEach((m) => {
        expect(staying.has(m.keeper)).toBe(true);
        expect(gone.has(m.keeper)).toBe(false);
        expect(m.keeper.streaks).toContain(m.to);
        if (m.keeper.damage) expect(p.demo.damage).toBeTruthy();
      }));
      checked += 1;
    })))));
    expect(checked).toBe(7 * 7 * 7 * 2 * 4);
  });

  it('a file that is gone holds nothing, and goes itself when another has it all', () => {
    const [a, b] = [demoOf('a', [1, 2]), demoOf('b', [1, 2])];
    expect(leaving([a, b], { gone: new Set([a]) })).toEqual(['a.dem']);
    expect(leaving([a, b], { gone: new Set([a, b]) })).toEqual([]);
    const [o, p] = [original(), piece()];
    expect(leaving([o, p, piece2()], { gone: new Set([p]) })).toEqual(['match_split1_anzio.dem']);
  });

  it('a damaged demo, or one with no camera data, never replaces one without the fault', () => {
    const longer = { playback_frames: 900000 };
    expect(leaving([demoOf('good', [1]), demoOf('bad', [1, 2], { damage: {}, ...longer })])).toEqual([]);
    expect(leaving([demoOf('good', [1]), demoOf('bad', [1, 2], { no_camera_data: true, ...longer })])).toEqual([]);
    expect(leaving([demoOf('good', [1, 2]), demoOf('bad', [1], { damage: {}, ...longer })])).toEqual(['bad.dem']);
    expect(leaving([original(), piece([1, 2], { damage: {} })])).toEqual(['match_split1_anzio.dem']);
  });

  it('leaves out demos an older version scanned, or not scanned yet', () => {
    expect(leaving([demoOf('a', [1, 2]), demoOf('old', [1, 2], { highlights_version: HIGHLIGHTS_VERSION - 1 })])).toEqual([]);
    expect(leaving([demoOf('a', [1, 2]), { path: 'C:\\demos\\b.dem' }])).toEqual([]);
  });

  it('a demo with no highlights stays: nothing says what it is', () => {
    expect(leaving([demoOf('a', [1]), demoOf('empty', [])])).toEqual([]);
  });

  it('says where a shorter highlight sits in the longer one', () => {
    const whole = demoOf('whole', [1, 2]);
    const cut = demoOf('cut', [2], { playback_frames: 900 });
    const part = cut.streaks[0];
    part.kills = part.kills.slice(1);
    part.victims = part.victims.slice(1);
    const [plan] = findCoveredDemos([cut, whole]);
    expect(plan.demo).toBe(cut);
    expect(plan.moves[0]).toMatchObject({ to: whole.streaks[1], at: 1 });
  });

  describe('for demos just added', () => {
    it('leaves out the one covered by the project, and an equal copy of one already there', () => {
      const [mine, cut, same] = [demoOf('z-mine', [1, 2], { modified_unix_secs: 1800000000 }), demoOf('cut', [1], { playback_frames: 900 }), demoOf('a-same', [1, 2])];
      expect(leaving([mine, cut, same], { added: new Set([cut, same]) }).sort()).toEqual(['a-same.dem', 'cut.dem']);
    });

    it('replaces the project\'s demo when the new one covers it', () => {
      const [short, full] = [demoOf('short', [1], { playback_frames: 900 }), demoOf('full', [1, 2])];
      const [plan] = findCoveredDemos([short, full], { added: new Set([full]) });
      expect(plan).toMatchObject({ demo: short, keepers: [full] });
    });

    it('leaves alone copies that were in the project before', () => {
      const [a, b, cut] = [demoOf('a', [1, 2]), demoOf('b', [1, 2]), demoOf('cut', [1], { playback_frames: 900 })];
      expect(leaving([a, b, cut], { added: new Set([cut]) })).toEqual(['cut.dem']);
    });
  });

  it('a demo that may not leave stays, and can still hold another\'s highlights', () => {
    const [a, b, c] = ['a', 'b', 'c'].map((n) => demoOf(n, [1, 2]));
    expect(leaving([a, b, c], { mayLeave: (d) => d !== c })).toEqual(['b.dem']);
  });
});

describe('demosWithCopies', () => {
  it('lists the copies of each recording, and nothing for a demo on its own', () => {
    const [a, b, alone] = [demoOf('a', [1, 2]), demoOf('b', [1]), demoOf('alone', [7, 8])];
    expect(demosWithCopies([a, alone, b])).toEqual([[a, b]]);
    expect(demosWithCopies(null)).toEqual([]);
  });

  it('joins two demos through a third that shares with both', () => {
    const demos = [demoOf('a', [1]), demoOf('b', [1, highlightOf(2)]), demoOf('c', [2])];
    expect(demosWithCopies(demos)[0]).toHaveLength(3);
  });
});

describe('copyHolders', () => {
  it('answers for fewer demos than it was worked out from', () => {
    const [a, b, c] = ['a', 'b', 'c'].map((n) => demoOf(n, [1, 2]));
    const holders = copyHolders([a, b, c]);
    expect(demosWithCopies([a, b], holders)).toEqual([[a, b]]);
    expect(findCoveredDemos([b, c], { holders }).map((p) => [p.demo, p.keepers])).toEqual([[c, [b]]]);
    expect(findCoveredDemos([c], { holders })).toEqual([]);
  });
});

describe('piecesOf', () => {
  it('lists the Split Maps pieces of the multi-map demos, later maps\' too', () => {
    const [o, p, p2, other] = [original(), piece(), piece2(), demoOf('other', [9])];
    expect(piecesOf([o, p], [o, p, p2, other])).toEqual([p, p2]);
    expect(piecesOf([p, other], [o, p, p2, other])).toEqual([]);
  });
});
