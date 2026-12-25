import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  recordingKind, isSplitPieceOf, splitPieceStems, isPieceNameOfMap, splitPieceTable, mapsWithPieces, killsContainedAt, findSameHighlights,
  hasKillClock, answeredDifferently,
} from './same_highlight.js';
import { KILL_TIME_TOLERANCE_SECONDS } from './highlight_time.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

// Shaped like a real project's demos (k4b00m7.dodstudio): `kills[i]` is
// `[tick, seconds, weapon]`, `victims[i]` who died.
const RECORDER = '76561197972576011';
const highlight = (kills, extra = {}) => ({
  steam_id: RECORDER,
  target_player: 'PMC $$$ m00cat',
  player_index: 4,
  kills: kills.map(([secs, weapon]) => [Math.round(secs * 392), secs, weapon]),
  victims: kills.map(([, , victim]) => victim),
  kill_count: kills.length,
  start_index: 0,
  end_index: kills.length - 1,
  ...extra,
});
const KILLS = [
  [[70.44, 'Colt', 'Manner']],
  [[85.37, 'K98', 'Manner'], [92.71, 'K98', 'S4igon'], [134.73, 'K98', 'Manner'], [145.59, 'K98', 'n1ghtm4r3']],
  [[166.47, 'Bazooka', 'n1ghtm4r3'], [175.41, 'Colt', 'Manner']],
];
const pov = (path, maps, streaks, extra = {}) => ({
  path, name: path.split('\\').pop(), is_pov: true, recorder_id: RECORDER, recorder_name: 'PMC $$$ m00cat',
  map_name: maps[0], signon_maps: maps, playback_frames: 290000, modified_unix_secs: 1700000000, streaks, ...extra,
});
const original = () => pov('C:\\POST\\dod\\3v3-round2-tensions-allies.dem', ['dod_tensions', 'dod_harrington'],
  KILLS.map((k) => highlight(k)), { playback_frames: 294602 });
const piece = (name = '3v3-round2-tensions-allies_dod_tensions.dem', streaks = KILLS.map((k) => highlight(k))) =>
  pov(`C:\\stock\\dod\\${name}`, ['dod_tensions'], streaks, { playback_frames: 292194, modified_unix_secs: 1800000000 });

describe('recordingKind', () => {
  it('names a POV demo by its recorder and an HLTV demo as HLTV', () => {
    expect(recordingKind({ is_pov: true, recorder_id: RECORDER })).toBe(`pov:${RECORDER}`);
    expect(recordingKind({ is_pov: false })).toBe('hltv');
  });

  it('gives null for a demo the scan did not say about, so it never matches', () => {
    expect(recordingKind({})).toBeNull();
    expect(recordingKind({ is_pov: true })).toBeNull();
  });
});

describe('isSplitPieceOf', () => {
  it('knows every name Split Maps gives a piece', () => {
    expect(splitPieceStems('m', ['dod_tensions', 'dod_orange'], 0)).toEqual(['m_split1_tensions', 'm_dod_tensions']);
    expect(splitPieceStems('m', ['dod_tensions', 'dod_tensions'], 0)).toEqual(['m_split1_tensions', 'm_dod_tensions_1']);
  });

  it('takes a one-map piece named after a two-map original, in any folder', () => {
    expect(isSplitPieceOf(piece(), original())).toBe(true);
    expect(isSplitPieceOf(piece('3v3-round2-tensions-allies_split1_tensions.dem'), original())).toBe(true);
  });

  it('builds the names native::demo_split writes (split_name_at, old_split_name_at), lower case', () => {
    expect(splitPieceStems('d', ['dod_anzio', 'dod_avalanche', 'dod_anzio'], 2)).toEqual(['d_split3_anzio', 'd_dod_anzio_3']);
    expect(splitPieceStems('d', ['dod_anzio', 'dod_avalanche'], 1)).toEqual(['d_split2_avalanche', 'd_dod_avalanche']);
  });

  it('refuses a demo whose name is not a piece name, or an original with one map', () => {
    expect(isSplitPieceOf(piece('3v3-round2-tensions-allies-copy.dem'), original())).toBe(false);
    expect(isSplitPieceOf(piece(), { ...original(), signon_maps: ['dod_tensions'] })).toBe(false);
    expect(isSplitPieceOf(original(), piece())).toBe(false);
  });
});

describe('killsContainedAt', () => {
  it('finds a cut-short highlight inside the full one', () => {
    const full = highlight(KILLS[1]);
    const cut = highlight(KILLS[1].slice(0, 2));
    expect(killsContainedAt(cut, full)).toBe(0);
    expect(killsContainedAt(full, cut)).toBe(-1);
  });

  it('allows kill times within the tolerance and no further', () => {
    const a = highlight([[70.44, 'Colt', 'Manner']]);
    const near = highlight([[70.44 + KILL_TIME_TOLERANCE_SECONDS * 0.9, 'Colt', 'Manner']]);
    const far = highlight([[70.44 + KILL_TIME_TOLERANCE_SECONDS * 2, 'Colt', 'Manner']]);
    expect(killsContainedAt(a, near)).toBe(0);
    expect(killsContainedAt(a, far)).toBe(-1);
  });

  it('needs the same victim and weapon', () => {
    const a = highlight([[70.44, 'Colt', 'Manner']]);
    expect(killsContainedAt(a, highlight([[70.44, 'Colt', 'someone else']]))).toBe(-1);
    expect(killsContainedAt(a, highlight([[70.44, 'Luger', 'Manner']]))).toBe(-1);
  });
});

describe('findSameHighlights', () => {
  it('marks every highlight of the original that its split piece holds, keeping the piece', () => {
    const o = original();
    const p = piece();
    const { repeats, demos } = findSameHighlights([o, p]);
    expect(repeats.size).toBe(3);
    expect(demos).toBe(1);
    o.streaks.forEach((s, i) => {
      const r = repeats.get(s);
      expect(r.keptDemo).toBe(p);
      expect(r.kept).toBe(p.streaks[i]);
      expect(r.number).toBe(i + 1);
      expect(r.piece).toBe(true);
    });
    p.streaks.forEach((s) => expect(repeats.has(s)).toBe(false));
  });

  it('keeps the original highlights no piece in the queue covers', () => {
    const o = original();
    o.streaks.push(highlight([[600.1, 'Garand', 'later']]));
    const { repeats } = findSameHighlights([o, piece()]);
    expect(repeats.has(o.streaks[3])).toBe(false);
  });

  it('keeps the original\'s highlight when the piece\'s has fewer kills', () => {
    const o = original();
    const short = KILLS.map((k) => highlight(k));
    short[1] = highlight(KILLS[1].slice(0, 2));
    const p = piece(undefined, short);
    const { repeats } = findSameHighlights([o, p]);
    expect(repeats.get(p.streaks[1]).kept).toBe(o.streaks[1]);
    expect(repeats.get(p.streaks[1]).at).toBe(0);
    expect(repeats.has(o.streaks[1])).toBe(false);
    expect(repeats.get(o.streaks[0]).kept).toBe(p.streaks[0]);
  });

  it('never matches a POV demo with an HLTV demo of the same match', () => {
    const o = original();
    const hltv = { ...piece('hltv-tensions.dem'), is_pov: false, recorder_id: undefined };
    expect(findSameHighlights([o, hltv]).repeats.size).toBe(0);
  });

  it('never matches two recorders\' POV demos', () => {
    const o = original();
    const other = piece();
    other.recorder_id = '76561197960265729';
    expect(findSameHighlights([o, other]).repeats.size).toBe(0);
  });

  it('matches two HLTV copies of one recording', () => {
    const hltv = (path, secs) => ({
      ...piece(), path, is_pov: false, recorder_id: undefined, modified_unix_secs: secs,
    });
    const old = hltv('C:\\Downloads\\rr1-dice-xeno-1.dem', 1100000000);
    const rewritten = hltv('C:\\stock\\dod\\rr1-dice-xeno-1.dem', 1795000000);
    const { repeats } = findSameHighlights([rewritten, old]);
    expect(repeats.size).toBe(3);
    rewritten.streaks.forEach((s) => expect(repeats.get(s).keptDemo).toBe(old));
  });

  it('keeps the older file of two byte-different copies of one length that are not pieces', () => {
    const recorded = { ...piece('wsod25_grp2_h1_m00cat.dem'), modified_unix_secs: 1755142869, playback_frames: 532333 };
    const patched = { ...piece('patched_m00cat.dem'), modified_unix_secs: 1791935932, playback_frames: 532333 };
    const { repeats } = findSameHighlights([patched, recorded]);
    patched.streaks.forEach((s) => expect(repeats.get(s).keptDemo).toBe(recorded));
    expect(repeats.get(patched.streaks[0]).piece).toBe(false);
  });

  it('takes a cut too short to share three kills when its kills are exactly the full demo\'s (#1963)', () => {
    const full = piece('full.dem');
    const cut = piece('cut.dem', [highlight(KILLS[0])]);
    const result = findSameHighlights([full, cut]);
    expect(result.repeats.get(cut.streaks[0])?.keptDemo ?? result.repeats.get(full.streaks[0])?.keptDemo).toBeDefined();
    cut.streaks[0].kills[0][0] += 1;
    expect(findSameHighlights([full, cut]).repeats.size).toBe(1);
    cut.streaks[0].kills[0][0] += 5;
    expect(findSameHighlights([full, cut]).repeats.size).toBe(0);
  });

  it('does not take a demo as a short cut when one of its highlights is not in the other', () => {
    const full = piece('full.dem');
    const other = piece('other.dem', [highlight(KILLS[0]), highlight([[300, 'K98', 'Manner']])]);
    expect(findSameHighlights([full, other]).repeats.size).toBe(0);
  });

  it('does not take one shared lone kill between two demos as the same recording', () => {
    // A hundredth of a second off: near enough for a long copy, not for a lone kill.
    const a = piece('match-a.dem', [highlight([[KILLS[0][0][0] + 0.01, 'Colt', 'Manner']])]);
    const b = piece('match-b.dem', [highlight([KILLS[0][0]]), highlight([[900, 'K98', 'x']])]);
    expect(findSameHighlights([a, b]).repeats.size).toBe(0);
  });

  it('takes one shared lone kill when the demo is named as the other\'s piece', () => {
    const o = { ...original(), streaks: [highlight(KILLS[0])] };
    const p = piece(undefined, [highlight(KILLS[0])]);
    expect(findSameHighlights([o, p]).repeats.get(o.streaks[0]).kept).toBe(p.streaks[0]);
  });

  it('never matches two highlights of one demo', () => {
    const d = piece('one.dem', [highlight(KILLS[1]), highlight(KILLS[1])]);
    expect(findSameHighlights([d]).repeats.size).toBe(0);
  });

  it('leaves out highlights of a demo with no map or no player', () => {
    const o = original();
    const p = { ...piece(), map_name: '' };
    expect(findSameHighlights([o, p]).repeats.size).toBe(0);
  });
});

describe('a demo whose kill clock does not tick', () => {
  // The bad USB-stick copy (#920) and its copy: every kill at 0.000932483 s.
  const frozen = (name, kills) => piece(name, kills.map((k) => highlight(k.map(([, w, v]) => [0.000932483, w, v]))));
  const ticks = (d) => { d.streaks.forEach((s, i) => s.kills.forEach((k, j) => { k[0] = 1000 * i + j; })); return d; };

  it('is told apart from a demo with one kill or a ticking clock', () => {
    expect(hasKillClock(ticks(frozen('bad.dem', KILLS)))).toBe(false);
    expect(hasKillClock(piece('good.dem'))).toBe(true);
    expect(hasKillClock(piece('one.dem', [highlight([[0.0009, 'BAR', 'x']])]))).toBe(true);
  });

  it('matches nothing, even a frozen copy of itself with the same victims and weapons', () => {
    const lone = [[[1, 'BAR', 'x']], [[2, 'BAR', 'x']], [[3, 'BAR', 'x']], KILLS[1]];
    const a = ticks(frozen('wsod25_ply2_m3_h2_m00cat.dem', lone));
    const b = ticks(frozen('primer_test.dem', [[[1, 'BAR', 'x'], [2, 'BAR', 'x'], [3, 'BAR', 'x'], [4, 'BAR', 'x']], KILLS[1]]));
    expect(findSameHighlights([a, b]).repeats.size).toBe(0);
  });

  it('matches nothing against a good copy either', () => {
    expect(findSameHighlights([ticks(frozen('bad.dem', KILLS)), piece('good-1.dem')]).repeats.size).toBe(0);
  });
});

describe('the kill time tolerance', () => {
  it('is tight enough to tell two recordings\' look-alike kills 0.034 s apart', () => {
    expect(KILL_TIME_TOLERANCE_SECONDS).toBeLessThan(0.034);
    const a = highlight([[70.44, 'Colt', 'Manner']]);
    expect(killsContainedAt(a, highlight([[70.474, 'Colt', 'Manner']]))).toBe(-1);
  });
});

describe('which copy is kept', () => {
  const copy = (name, extra = {}) => ({ ...piece(name), ...extra });

  it('keeps the copy holding the owner\'s work over an older one', () => {
    const old = copy('old.dem', { modified_unix_secs: 1 });
    const worked = copy('worked.dem');
    worked.streaks[1].selected = true;
    const { repeats } = findSameHighlights([old, worked]);
    expect(repeats.get(old.streaks[1]).keptDemo).toBe(worked);
    // Only that highlight: the others have no work on either side, so the older file keeps them.
    expect(repeats.get(worked.streaks[0]).keptDemo).toBe(old);
  });

  it('keeps a copy that plays over a damaged, missing or frozen-camera one', () => {
    ['damage', 'missing', 'no_camera_data'].forEach((field) => {
      const bad = copy('bad.dem', { modified_unix_secs: 1, [field]: field === 'damage' ? { after_secs: 900 } : true });
      const good = copy('good.dem');
      expect(findSameHighlights([bad, good]).repeats.get(bad.streaks[0]).keptDemo).toBe(good);
    });
  });

  it('keeps the longer recording over the older file', () => {
    const old = copy('old.dem', { modified_unix_secs: 1, playback_frames: 1000 });
    const longer = copy('longer.dem', { playback_frames: 2000 });
    expect(findSameHighlights([old, longer]).repeats.get(old.streaks[0]).keptDemo).toBe(longer);
  });
});

describe('answers on the two copies', () => {
  it('keeps both copies of a highlight answered differently, each naming the other', () => {
    const o = original();
    const p = piece();
    o.streaks[0].curation = 'Keep';
    p.streaks[0].curation = 'Skip';
    const { repeats, conflicts } = findSameHighlights([o, p]);
    expect(repeats.has(o.streaks[0])).toBe(false);
    expect(conflicts.get(o.streaks[0]).otherDemo).toBe(p);
    expect(conflicts.get(p.streaks[0]).otherDemo).toBe(o);
    expect(repeats.has(o.streaks[1])).toBe(true);
  });

  it('takes the same mark with different notes as answered differently', () => {
    const a = { curation: 'Maybe', notes: 'idk' };
    expect(answeredDifferently(a, { curation: 'Maybe', notes: '' })).toBe(true);
    expect(answeredDifferently(a, { curation: 'Maybe', notes: ' idk ' })).toBe(false);
    expect(answeredDifferently(a, {})).toBe(false);
  });

  it('shows the original\'s answer on its piece without writing it', () => {
    const o = original();
    const p = piece();
    o.streaks[2].curation = 'Keep';
    o.streaks[2].notes = 'pistols';
    const { repeats, answeredElsewhere } = findSameHighlights([o, p]);
    // The piece comes before the copy with work: the original is still the repeat.
    expect(repeats.get(o.streaks[2]).kept).toBe(p.streaks[2]);
    expect(answeredElsewhere.get(p.streaks[2])).toMatchObject({ demo: o, curation: 'Keep', notes: 'pistols' });
    expect(p.streaks[2].curation).toBeUndefined();
    expect(p.streaks[2].notes).toBeUndefined();
  });

  it('shows a lesser copy\'s answer on the kept highlight without writing it', () => {
    const o = original();
    const short = KILLS.map((k) => highlight(k));
    short[1] = highlight(KILLS[1].slice(0, 2), { curation: 'Keep', notes: 'two K98' });
    const p = piece(undefined, short);
    const { repeats, answeredElsewhere } = findSameHighlights([o, p]);
    expect(repeats.get(p.streaks[1]).kept).toBe(o.streaks[1]);
    expect(answeredElsewhere.get(o.streaks[1])).toMatchObject({ demo: p, curation: 'Keep', notes: 'two K98' });
    expect(o.streaks[1].curation).toBeUndefined();
  });
});

describe('a demo whose kill clock barely ticks', () => {
  // Kills at different ticks on two times only (0.0009 s and 0.0010 s).
  const twoTimes = (name) => {
    const d = piece(name, KILLS.map((k) => highlight(k)));
    d.streaks.forEach((s, i) => s.kills.forEach((kill, j) => { kill[0] = 1000 * i + j; kill[1] = (i + j) % 2 ? 0.001 : 0.0009; }));
    return d;
  };

  it('counts as having no clock when half or more of its kills share a time', () => {
    expect(hasKillClock(twoTimes('bad.dem'))).toBe(false);
  });

  it('keeps its clock when only a few kills share a time', () => {
    const d = piece('good.dem');
    d.streaks[1].kills[1][1] = d.streaks[1].kills[0][1];
    expect(hasKillClock(d)).toBe(true);
  });

  it('counts kills at one tick (a grenade\'s two) once', () => {
    const d = piece('nade.dem', [highlight([[10, 'Grenade', 'a'], [10, 'Grenade', 'b']]), highlight([[50, 'K98', 'c']])]);
    d.streaks[0].kills[1][0] = d.streaks[0].kills[0][0];
    expect(hasKillClock(d)).toBe(true);
  });

  it('matches nothing', () => {
    expect(findSameHighlights([twoTimes('a.dem'), twoTimes('b.dem')]).repeats.size).toBe(0);
  });
});

describe('which copy is kept, round two', () => {
  const copy = (name, extra = {}) => ({ ...piece(name), ...extra });

  it('takes lengths within 1% as equal, so the older file wins over a copy a frame longer', () => {
    const real = copy('k4-ktps9w3-ih-anzio-allies.dem', { modified_unix_secs: 1772418744, playback_frames: 729828 });
    const probe = copy('probe_anzio_beach.dem', { modified_unix_secs: 1787699054, playback_frames: 729829 });
    expect(findSameHighlights([probe, real]).repeats.get(probe.streaks[0]).keptDemo).toBe(real);
  });

  it('keeps a copy that plays over a damaged one holding the owner\'s work', () => {
    const damaged = copy('damaged.dem', { damage: { after_secs: 900 } });
    damaged.streaks[0].curation = 'Keep';
    const clean = copy('clean.dem');
    expect(findSameHighlights([damaged, clean]).repeats.get(damaged.streaks[0]).keptDemo).toBe(clean);
  });
});

describe('tied to the Rust split names (#1590)', () => {
  // The table native/src/demo_split_tests.rs also checks against split_name_at
  // and old_split_name_at: a rename on either side fails a test.
  const cases = JSON.parse(fs.readFileSync(path.join(repo, 'test-fixtures', 'split_piece_names.json'), 'utf8'));

  it('splitPieceStems gives the names the Rust side writes', () => {
    expect(cases.length).toBeGreaterThan(0);
    cases.forEach(({ stem, maps, index, name, old_name: oldName }) => {
      expect(splitPieceStems(stem, maps, index)).toEqual([name, oldName].map((n) => n.toLowerCase()));
    });
  });
});

describe('the pieces of a demo in a queue (#2076)', () => {
  const maps = ['dod_anzio', 'dod_flash'];
  const queued = (name, map, extra = {}) => ({ path: `D:\\p\\${name}.dem`, signon_maps: [map], ...extra });
  const cases = JSON.parse(fs.readFileSync(path.join(repo, 'test-fixtures', 'split_piece_names.json'), 'utf8'));

  it('isPieceNameOfMap takes every name the Rust side writes, and a repaired copy\'s when asked', () => {
    cases.forEach(({ stem, maps: m, index, name, old_name: oldName }) => {
      expect(isPieceNameOfMap(name.toLowerCase(), stem.toLowerCase(), m, index)).toBe(true);
      expect(isPieceNameOfMap(oldName.toLowerCase(), stem.toLowerCase(), m, index)).toBe(true);
    });
    expect(isPieceNameOfMap('m_repaired_split1_anzio', 'm', maps, 0)).toBe(false);
    expect(isPieceNameOfMap('m_repaired_split1_anzio', 'm', maps, 0, { repaired: true })).toBe(true);
  });
  it('splitPieceTable lists one-map demos under their stem and without a collision suffix', () => {
    const table = splitPieceTable([queued('m_split1_anzio (2)', 'dod_anzio'), { path: 'D:\\p\\two.dem', signon_maps: maps }]);
    expect([...table.keys()].sort()).toEqual(['m_split1_anzio', 'm_split1_anzio (2)']);
  });
  it('mapsWithPieces counts the maps that have a piece, and is null for a one-map demo', () => {
    const table = splitPieceTable([queued('m_split2_flash', 'dod_flash')]);
    expect(mapsWithPieces({ path: 'E:\\m.dem', signon_maps: maps }, table)).toEqual({ have: 1, of: 2, held: [1] });
    expect(mapsWithPieces({ path: 'E:\\m.dem', signon_maps: ['dod_flash'] }, table)).toBe(null);
  });
});

describe('a kill clock that barely ticks, to a hair (#1590)', () => {
  it('counts times within the matching tolerance as one time', () => {
    const d = piece('jitter.dem', KILLS.map((k) => highlight(k)));
    let n = 0;
    d.streaks.forEach((s, i) => s.kills.forEach((kill, j) => { kill[0] = 1000 * i + j; kill[1] = 0.0009 + 0.00001 * n++; }));
    expect(hasKillClock(d)).toBe(false);
    expect(findSameHighlights([d, piece('good.dem')]).repeats.size).toBe(0);
  });

  it('keeps a real clock whose kills are a few seconds apart', () => {
    expect(hasKillClock(piece('good.dem'))).toBe(true);
  });
});

describe('three copies of nearly one length (#1590)', () => {
  // 1000, 995 and 989: the first two and the last two are within 1%, the
  // first and last are not. Compared pair by pair that made a circle (the
  // older of 1000/995, the older of 995/989, the longer of 1000/989), so
  // the kept copy depended on the order the demos came in.
  const make = () => [
    { ...piece('a.dem'), playback_frames: 1000, modified_unix_secs: 3 },
    { ...piece('b.dem'), playback_frames: 995, modified_unix_secs: 2 },
    { ...piece('c.dem'), playback_frames: 989, modified_unix_secs: 1 },
  ];
  const permutations = (xs) => (xs.length <= 1 ? [xs] : xs.flatMap((x, i) => permutations([...xs.slice(0, i), ...xs.slice(i + 1)]).map((p) => [x, ...p])));

  it('keeps the same copy whatever order the demos come in', () => {
    const kept = new Set();
    permutations(make()).forEach((demos) => {
      const { repeats } = findSameHighlights(demos);
      const keptDemo = demos.find((d) => !repeats.has(d.streaks[0]));
      kept.add(keptDemo.path);
    });
    expect([...kept].map((p) => p.split(/[\\/]/).pop())).toEqual(['b.dem']);
  });
});

describe('a short demo with a quick double (#1590)', () => {
  it('keeps its clock when 5 or more kill ticks hold one pair within the tolerance', () => {
    const d = piece('quick.dem', [highlight([[100, 'K98', 'a'], [100.015, 'K98', 'b'], [130, 'K98', 'c'], [160, 'K98', 'd'], [190, 'K98', 'e']])]);
    d.streaks[0].kills.forEach((k, i) => { k[0] = 100 + i; });
    expect(hasKillClock(d)).toBe(true);
  });

  it('counts a demo of three kill ticks with such a pair as stuck, on purpose', () => {
    const d = piece('quick3.dem', [highlight([[100, 'K98', 'a'], [100.015, 'K98', 'b'], [100.5, 'K98', 'c']])]);
    d.streaks[0].kills.forEach((k, i) => { k[0] = 100 + i; });
    expect(hasKillClock(d)).toBe(false);
  });
});
