import { describe, it, expect } from 'vitest';
import { demosWithCopies, findCoveredDemos, laterMapsWithoutPiece } from './covered_demos.js';
import { HIGHLIGHTS_VERSION } from './scan_version.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const leaving = (demos, options) => findCoveredDemos(demos, options).map((p) => p.demo.name);
const original = (ks = [1, 2], extra = {}) => demoOf('match', ks, { signon_maps: ['dod_anzio', 'dod_flash'], playback_frames: 200000, ...extra });
const piece = (ks = [1, 2], extra = {}) => demoOf('match_split1_anzio', ks, extra);

describe('findCoveredDemos', () => {
  it('lets the original go when its Split Maps piece has every highlight', () => {
    const [o, p] = [original(), piece()];
    const [plan] = findCoveredDemos([o, p]);
    expect(plan.demo).toBe(o);
    expect(plan.keepers).toEqual([p]);
    expect(plan.moves).toEqual([0, 1].map((i) => ({ from: o.streaks[i], to: p.streaks[i], keeper: p, at: 0 })));
  });

  it('keeps an original with a highlight no piece has, and the piece too when it has one of its own', () => {
    expect(leaving([original([1, 2, 3]), piece()])).toEqual(['match_split1_anzio.dem']);
    expect(leaving([original([1, 2, 3]), piece([1, 2, 4])])).toEqual([]);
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
    expect(leaving([o, p], { gone: new Set([p]) })).toEqual(['match_split1_anzio.dem']);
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

describe('laterMapsWithoutPiece', () => {
  const o = original([1], { signon_maps: ['dod_anzio', 'dod_flash', 'dod_kalt'] });
  it('names the later maps no piece here has', () => {
    expect(laterMapsWithoutPiece(o, [piece()])).toEqual(['dod_flash', 'dod_kalt']);
    expect(laterMapsWithoutPiece(o, [piece(), demoOf('match_split2_flash', [], { map_name: 'dod_flash', signon_maps: ['dod_flash'] })])).toEqual(['dod_kalt']);
    expect(laterMapsWithoutPiece(piece(), [o])).toEqual([]);
  });
});
