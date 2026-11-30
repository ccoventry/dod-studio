import { describe, it, expect } from 'vitest';
import {
  recordingKind, isSplitPieceOf, splitPieceStems, killsContainedAt, findSameHighlights,
  applyRepeatWork, hasReviewWork, KILL_TIME_TOLERANCE_SECONDS,
} from './same_highlight.js';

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

  it('keeps the older file of two byte-different copies that are not pieces', () => {
    const recorded = { ...piece('wsod25_grp2_h1_m00cat.dem'), modified_unix_secs: 1755142869 };
    const patched = { ...piece('patched_m00cat.dem'), modified_unix_secs: 1791935932, playback_frames: 300000 };
    const { repeats } = findSameHighlights([patched, recorded]);
    patched.streaks.forEach((s) => expect(repeats.get(s).keptDemo).toBe(recorded));
    expect(repeats.get(patched.streaks[0]).piece).toBe(false);
  });

  it('does not take one shared lone kill between two demos as the same recording', () => {
    const a = piece('match-a.dem', [highlight([KILLS[0][0]])]);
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

describe('applyRepeatWork', () => {
  const pair = () => {
    const from = highlight(KILLS[1]);
    const to = highlight(KILLS[1]);
    return { from, repeat: { kept: to, at: 0 } };
  };

  it('carries the mark, the note and the Kill Range onto a kept highlight with none', () => {
    const { from, repeat } = pair();
    Object.assign(from, { curation: 'Keep', notes: 'flick', start_index: 1, end_index: 2 });
    expect(applyRepeatWork(from, repeat)).toBe(true);
    expect(repeat.kept).toMatchObject({ curation: 'Keep', notes: 'flick', start_index: 1, end_index: 2 });
  });

  it('never overwrites the kept highlight\'s own work', () => {
    const { from, repeat } = pair();
    from.curation = 'Keep';
    repeat.kept.notes = 'mine';
    expect(applyRepeatWork(from, repeat)).toBe(false);
    expect(repeat.kept.curation).toBeUndefined();
  });

  it('moves the Kill Range by where the repeat sits in a longer kept highlight', () => {
    const from = highlight(KILLS[1].slice(1, 3), { start_index: 1, end_index: 1 });
    const repeat = { kept: highlight(KILLS[1]), at: 1 };
    applyRepeatWork(from, repeat);
    expect(repeat.kept.start_index).toBe(2);
    expect(repeat.kept.end_index).toBe(2);
  });

  it('leaves an untouched range alone when only the mark carries', () => {
    const from = highlight(KILLS[1].slice(0, 2), { curation: 'Maybe' });
    const repeat = { kept: highlight(KILLS[1]), at: 0 };
    applyRepeatWork(from, repeat);
    expect(repeat.kept.end_index).toBe(3);
    expect(hasReviewWork(repeat.kept)).toBe(true);
  });

  it('does nothing for a repeat with no work', () => {
    const { from, repeat } = pair();
    expect(applyRepeatWork(from, repeat)).toBe(false);
  });
});
