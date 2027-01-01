import { describe, it, expect } from 'vitest';
import { REPAIRABLE_BYTES, copyHolders, demosWithCopies, findCoveredDemos, piecesOf } from './covered_demos.js';
import { HIGHLIGHTS_VERSION } from './scan_version.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const leaving = (demos, options) => findCoveredDemos(demos, options).map((p) => p.demo.name);
/** Cut off in its last frame, and broken by a gap Repair can read past. */
const cutEnd = { read_up_to_secs: 900, bytes_unread: 451, reason: 'x' };
const gap = { read_up_to_secs: 100, bytes_unread: 70 << 20, reason: 'x' };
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
    it('goes too when its header names a map with a folder (#2273)', () => {
      const o = original([1, 2], { signon_maps: ['dod_anzio', 'sub/dod_flash'] });
      expect(leaving([o, piece(), piece2()])).toEqual(['match.dem']);
    });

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
      expect(leaving([original(), piece(), piece2({ damage: cutEnd })])).toEqual([]);
      expect(leaving([original(), piece(), piece2({ recorder_id: '76561197960265729' })])).toEqual([]);
      const twice = original([1, 2], { signon_maps: ['dod_anzio', 'dod_flash', 'dod_flash'] });
      expect(leaving([twice, piece(), piece2()])).toEqual([]);
      const third = demoOf('match_split3_flash', [9], { map_name: 'dod_flash', signon_maps: ['dod_flash'] });
      expect(leaving([twice, piece(), piece2(), third])).toEqual(['match.dem']);
    });

    it('a file with the name of a later map\'s piece but another map in it holds nothing', () => {
      const stale = piece2({ map_name: 'dod_kalt', signon_maps: ['dod_kalt'] });
      expect(leaving([original(), piece(), stale])).toEqual([]);
      expect(leaving([original(), piece(), piece2({ signon_maps: ['DoD_Flash'] })])).toEqual(['match.dem']);
    });

    it('an unrelated, longer recording of the same maps holds no later map', () => {
      const unrelated = demoOf('unrelated', [11, 12], { signon_maps: ['dod_anzio', 'dod_flash'], playback_frames: 400000 });
      expect(leaving([original(), piece(), unrelated])).toEqual([]);
    });

    it('a cut-off original stays beside a later map\'s piece that is cut off too, and beside a damaged whole copy', () => {
      const damaged = original([1, 2], { damage: cutEnd });
      expect(leaving([damaged, piece(), piece2({ damage: cutEnd })])).toEqual([]);
      expect(leaving([damaged, piece(), piece2({ damage: gap })])).toEqual([]);
      expect(leaving([damaged, piece(), piece2()])).toEqual(['match.dem']);
      const padded = original([1, 2], { path: 'C:\\demos\\a-padded.dem', name: 'a-padded.dem', file_key: 'k2', playback_frames: 204000, damage: cutEnd });
      expect(leaving([damaged, padded])).toEqual([]);
    });

    // Repair & Split names its pieces after the repaired copy, `_repaired`, or
    // `_repaired-2` when an older repair sat beside it (#2425).
    it('lets the original go when its repaired copy\'s pieces have every map and highlight', () => {
      for (const repair of ['_repaired', '_repaired-2', '_Repaired-12']) {
        const first = demoOf(`match${repair}_split1_anzio`, [1, 2]);
        const later = demoOf(`match${repair}_split2_flash`, [7, 8], { map_name: 'dod_flash', signon_maps: ['dod_flash'] });
        expect(leaving([original(), first, later]), repair).toEqual(['match.dem']);
        expect(leaving([original([1, 2], { damage: cutEnd }), first, later]), repair).toEqual(['match.dem']);
      }
    });

    it('a damaged original with a part Repair can read past stays beside its repaired pieces', () => {
      const first = demoOf('match_repaired-2_split1_anzio', [1, 2]);
      const later = demoOf('match_repaired-2_split2_flash', [7, 8], { map_name: 'dod_flash', signon_maps: ['dod_flash'] });
      expect(leaving([original([1, 2], { damage: gap }), first, later])).toEqual([]);
    });

    it('a number no repair gives, or another demo\'s repair, holds no later map', () => {
      for (const name of ['match_repaired-1_split2_flash', 'match_repaired-02_split2_flash', 'match_repaired-x_split2_flash', 'other_repaired_split2_flash']) {
        expect(leaving([original(), piece(), demoOf(name, [7, 8], { map_name: 'dod_flash', signon_maps: ['dod_flash'] })]), name).toEqual([]);
      }
    });

    it('stays when its pieces are shorter together: one was split from a cut-off copy', () => {
      const short = piece2({ playback_frames: 90000 });
      expect(leaving([original(), piece(), short])).toEqual([]);
      // The whole piece beside the short one holds the map.
      const whole = piece2({ path: 'D:/other/match_split2_flash.dem', file_key: 'k2', streaks: [] });
      expect(leaving([original(), piece(), short, whole])).toContain('match.dem');
      expect(leaving([original(), piece(), piece2({ playback_frames: 99998 })])).toEqual(['match.dem']);
      expect(leaving([original(), piece(), piece2({ playback_frames: 99997 })])).toEqual([]);
      expect(leaving([original(), piece(), piece2({ playback_frames: undefined })])).toEqual([]);
      // Two short pieces of one map don't add up: they hold the same part of it.
      const shorter = (extra) => piece2({ playback_frames: 60000, ...extra });
      expect(leaving([original(), piece(), shorter(), shorter({ path: 'D:/other/match_split2_flash.dem', file_key: 'k3', streaks: [] })])).toEqual([]);
    });

    it('a first-map piece of another recording with the same name lends no length', () => {
      const stranger = piece([21, 22], { path: 'D:/b/match_split1_anzio.dem', file_key: 'k4', playback_frames: 150000 });
      const short = piece2({ playback_frames: 60000 });
      expect(leaving([original(), piece(), short])).toEqual([]);
      expect(leaving([original(), piece(), short, stranger])).toEqual([]);
      expect(leaving([original(), piece(), piece2(), stranger])).toEqual(['match.dem']);
    });

    it('stays when its first map has no highlights: nothing shows the pieces are its own', () => {
      expect(leaving([original([]), piece([]), piece2()])).toEqual([]);
    });

    it('stays when its first map is in another copy, not its piece: their lengths prove nothing', () => {
      expect(leaving([original(), demoOf('firstmap', [1, 2]), piece2({ playback_frames: 200000 })])).not.toContain('match.dem');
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
      const damage = (n) => (n === broken ? { damage: cutEnd } : {});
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
    expect(leaving([demoOf('good', [1]), demoOf('bad', [1, 2], { damage: cutEnd, ...longer })])).toEqual([]);
    expect(leaving([demoOf('good', [1]), demoOf('bad', [1, 2], { no_camera_data: true, ...longer })])).toEqual([]);
    expect(leaving([demoOf('good', [1, 2]), demoOf('bad', [1], { damage: cutEnd, ...longer })])).toEqual(['bad.dem']);
    expect(leaving([original(), piece([1, 2], { damage: cutEnd })])).toEqual(['match_split1_anzio.dem']);
  });

  describe('a damaged demo Repair can bring more of back', () => {
    const broken = (extra = {}) => demoOf('broken', [1], { playback_frames: 50000, damage: gap, ...extra });

    it('stays beside a shorter sound copy, whichever was added', () => {
      const [short, d] = [demoOf('short', [1], { playback_frames: 900 }), broken()];
      expect(leaving([short, d])).toEqual([]);
      expect(leaving([short, d], { added: new Set([d]) })).toEqual([]);
      expect(leaving([d, short], { added: new Set([short]) })).toEqual([]);
    });

    it('stays beside a longer sound copy too: no length or size proves that one has the rest', () => {
      expect(leaving([demoOf('full', [1, 2, 3], { playback_frames: 900000 }), broken()])).toEqual([]);
    });

    it('can leave when the unread part is too small to repair, and stays when its size is unknown', () => {
      const beside = (damage) => leaving([demoOf('full', [1, 2]), broken({ damage })]);
      expect(beside(cutEnd)).toEqual(['broken.dem']);
      expect(beside({ ...gap, bytes_unread: REPAIRABLE_BYTES - 1 })).toEqual(['broken.dem']);
      expect(beside({ ...gap, bytes_unread: REPAIRABLE_BYTES })).toEqual([]);
      expect(beside({})).toEqual([]);
    });

    it('stays when its gap hid its later maps', () => {
      expect(leaving([original([1, 2], { signon_maps: ['dod_anzio'], damage: gap }), piece()])).toEqual([]);
    });

    it('never stands in for another damaged demo', () => {
      const tail = demoOf('tail', [1], { playback_frames: 900, damage: cutEnd });
      expect(leaving([broken({ streaks: [highlightOf(1), highlightOf(2)] }), tail])).toEqual([]);
    });
  });

  it('a demo whose maps are not known stays', () => {
    const [full, unknown] = [demoOf('full', [1, 2]), demoOf('unknown', [1], { signon_maps: [], playback_frames: 900 })];
    expect(leaving([full, unknown])).toEqual([]);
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

describe('a demo and a copy with its start and another end (#1972)', () => {
  const twin = (name, tail, extra = {}) => demoOf(name, [1, 2], { file_key: 'key-m4', file_tail: tail, ...extra });
  const [whole, bad] = [twin('m4', 'e1'), twin('m4 bad', 'e2')];

  it('both stay when the scan faults neither, whichever sorts first or was there before', () => {
    expect(leaving([whole, bad])).toEqual([]);
    expect(leaving([whole, bad], { added: new Set([whole, bad]) })).toEqual([]);
    expect(leaving([whole, bad], { added: new Set([bad]) })).toEqual([]);
    expect(leaving([whole, bad], { added: new Set([whole]) })).toEqual([]);
  });

  it('so do two that end the same and were read whole and differ (#1584)', () => {
    const [good, inside] = [twin('m4', 'e1', { file_full: 'a' }), twin('m4 bad', 'e1', { file_full: 'b' })];
    expect(leaving([good, inside], { added: new Set([good]) })).toEqual([]);
    expect(leaving([good, inside], { added: new Set([inside]) })).toEqual([]);
    expect(leaving([good, { ...inside, damage: cutEnd }])).toEqual(['m4 bad.dem']);
  });

  it('the damaged one leaves when the scan says which it is', () => {
    expect(leaving([whole, twin('m4 bad', 'e2', { damage: cutEnd })])).toEqual(['m4 bad.dem']);
  });

  it('one whose end is not known, or that is the same file, leaves as any copy does', () => {
    expect(leaving([whole, twin('m4 b', undefined)])).toHaveLength(1);
    expect(leaving([whole, twin('m4 b', 'e1')])).toHaveLength(1);
  });
});

describe('piecesOf', () => {
  it('lists the Split Maps pieces of the multi-map demos, later maps\' too', () => {
    const [o, p, p2, other] = [original(), piece(), piece2(), demoOf('other', [9])];
    expect(piecesOf([o, p], [o, p, p2, other])).toEqual([p, p2]);
    expect(piecesOf([p, other], [o, p, p2, other])).toEqual([]);
  });
});
