import { describe, it, expect } from 'vitest';
import { DEFAULT_LIKELY, fitsLikely } from './likely_keeps.js';
import { keptOf, learnedFrom, markedHighlights, withChange } from './likely_keeps_learning.js';
import { STRINGS } from './strings.js';

let nextTick = 0;
/** `marked` highlights with these kills, `kept` of them Keep and the rest Skip. Every number here is made up. */
const marks = (marked, kept, weapons, extra = {}) => Array.from({ length: marked }, (_, i) => ({
  steam_id: '1', curation: i < kept ? 'Keep' : 'Skip', headshots: weapons.map(() => 'no'),
  shots: weapons.map(() => null), through: weapons.map(() => null),
  kills: weapons.map((w) => [nextTick += 1, 0, w]), ...extra,
}));
const RIFLE = ['K98'];
const TWO = ['K98', 'K98'];
const THREE = ['K98', 'K98', 'K98'];
const FOUR = [...THREE, 'K98'];
const WALL = { through: ['wall'] };
const HEADSHOT = { headshots: ['yes'] };
const ticks = (...kinds) => ({ ...DEFAULT_LIKELY, kinds });

describe('the marks learned from', () => {
  it('count one moment once, whichever copy or project it was marked in', () => {
    const [a, b, c] = marks(3, 3, THREE);
    const library = { key: { name: 'x.dem', highlights: { 1: { ...a, curation: 'Skip' }, 2: c, 3: { ...c, notes: 'x', curation: undefined, kills: [[1, 0, 'K98']] } } } };
    const found = markedHighlights([{ streaks: [a, b] }, { streaks: [{ ...a }] }], library);
    expect(found).toEqual([a, b, c]);
  });

  it('leave out a mark cleared since the library was read, and keep one never marked in this queue', () => {
    const [a, b] = marks(2, 2, THREE);
    const library = { key: { highlights: { 1: { ...a }, 2: { ...b } } } };
    const queue = [{ streaks: [a, b].map((s) => ({ ...s, curation: undefined })) }];
    expect(markedHighlights(queue, library)).toEqual([a, b]);
    expect(markedHighlights(queue, library, (s) => s === queue[0].streaks[0])).toEqual([b]);
  });

  it('tell two highlights on one tick apart by the weapon and the victim', () => {
    const [a] = marks(1, 1, RIFLE, { victims: ['Victim One'] });
    const otherGun = { ...a, kills: [[a.kills[0][0], 0, 'BAR']] };
    const otherVictim = { ...a, victims: ['Victim Two'] };
    const sameWithout = { ...a, victims: undefined };
    expect(markedHighlights([{ streaks: [a, otherGun, otherVictim, sameWithout] }])).toEqual([a, otherGun, otherVictim]);
  });

  it('count a highlight once when a newer scan added a kill to it, or named its player', () => {
    const [grown] = marks(1, 1, FOUR, { target_player: 'Player' });
    const before = { ...grown, kills: grown.kills.slice(0, 3) };
    const later = { ...grown, kills: grown.kills.slice(1) };
    const unnamed = { ...grown, steam_id: undefined };
    const library = { key: { highlights: { 1: before, 2: unnamed, 3: later } } };
    expect(markedHighlights([{ streaks: [grown] }], library)).toEqual([grown]);
    expect(markedHighlights([{ streaks: [before] }], { key: { highlights: { 1: grown } } })).toEqual([before]);
    const someoneElse = { ...before, steam_id: '2' };
    expect(markedHighlights([{ streaks: [grown, someoneElse] }])).toEqual([grown, someoneElse]);
  });

  it('leave out the unmarked, and count Maybe as not kept', () => {
    const [a, b] = marks(2, 2, THREE);
    const found = markedHighlights([{ streaks: [a, { ...b, curation: 'Maybe' }, { ...marks(1, 0, THREE)[0], curation: undefined }] }]);
    expect(keptOf(found, 'kills', DEFAULT_LIKELY)).toEqual({ marked: 2, kept: 1 });
  });

  it('count a kind only where no other tick plays the highlight', () => {
    const both = marks(20, 20, ['K98', 'K98', 'Spade']);
    const small = marks(12, 3, ['Spade']);
    expect(keptOf([...both, ...small], 'melee', DEFAULT_LIKELY)).toEqual({ marked: 12, kept: 3 });
    expect(keptOf([...both, ...small], 'melee', ticks('melee'))).toEqual({ marked: 32, kept: 23 });
    expect(keptOf([...both, ...small], 'kills', DEFAULT_LIKELY)).toEqual({ marked: 0, kept: 0 });
    expect(keptOf([...both, ...small], 'kills', ticks('kills'))).toEqual({ marked: 20, kept: 20 });
  });
});

describe('what the marks say', () => {
  const say = (list, t = DEFAULT_LIKELY) => learnedFrom(list, t);

  it('is nothing for a new user, nor on nine marks of a kind', () => {
    expect(say([])).toEqual({ state: 'few-marks' });
    expect(say(marks(9, 9, RIFLE, WALL))).toEqual({ state: 'few-marks' });
  });

  it('is that something has to be ticked first', () => {
    expect(say(marks(30, 20, THREE), ticks())).toEqual({ state: 'none-ticked' });
  });

  it('is that the ticks fit, when a ticked kind is kept often and none calls for a change', () => {
    expect(say([...marks(40, 16, THREE), ...marks(60, 7, RIFLE, HEADSHOT)])).toEqual({ state: 'fits' });
  });

  it('offers a tick for a kind kept one time in four, with two Keeps to spare', () => {
    const wall = (kept) => say([...marks(40, 16, THREE), ...marks(20, kept, RIFLE, WALL)]);
    expect(wall(7)).toMatchObject({ state: 'change', change: 'tick', kind: 'wallshot', marked: 20, kept: 7 });
    expect(wall(6)).toEqual({ state: 'fits' });
  });

  it('offers to take a tick off when even two more Keeps would leave it under one in four', () => {
    const melee = (kept) => say([...marks(40, 16, THREE), ...marks(20, kept, ['Spade'])]);
    expect(melee(2)).toMatchObject({ change: 'untick', kind: 'melee' });
    expect(melee(3)).toEqual({ state: 'fits' });
  });

  it('offers a lower kills number only for what it would add', () => {
    // Two or more are kept often enough together, but not the two-kill ones.
    expect(say([...marks(60, 40, THREE), ...marks(40, 5, TWO)])).toEqual({ state: 'fits' });
    expect(say([...marks(60, 40, THREE), ...marks(40, 14, TWO)])).toMatchObject({ change: 'lower', minKills: 2, marked: 40, kept: 14 });
  });

  it('offers a higher kills number when this one is kept too seldom, else no kills tick', () => {
    expect(say([...marks(80, 4, THREE), ...marks(20, 12, FOUR)])).toMatchObject({ change: 'raise', minKills: 4, marked: 100, kept: 16 });
    expect(say(marks(80, 4, THREE))).toMatchObject({ change: 'untick', kind: 'kills' });
  });

  it('offers a higher kills number only for what it plays that no other tick does', () => {
    const bigMelee = marks(40, 40, [...THREE, 'Spade']);
    const learned = say([...marks(40, 0, THREE), ...bigMelee]);
    expect(learned).toMatchObject({ change: 'untick', kind: 'kills', marked: 40, kept: 0 });
    expect(STRINGS.LIKELY_KEEPS.changeWhy(learned, DEFAULT_LIKELY)).toBe('You keep 0% of highlights with 3 or more kills that no other tick plays.');
    expect(STRINGS.LIKELY_KEEPS.changeWhy(learned, ticks('kills'))).toBe('You keep 0% of highlights with 3 or more kills.');
  });

  it('offers no lower kills number while this one is kept too seldom', () => {
    expect(say([...marks(100, 5, THREE), ...marks(20, 10, TWO)])).toMatchObject({ change: 'untick', kind: 'kills' });
  });

  it('offers no kills tick for the big melee highlights that melee already plays', () => {
    const melee = marks(20, 14, ['K98', 'K98', 'Spade']);
    expect(say([...melee, ...marks(8, 0, THREE)], ticks('melee', 'noscope'))).toEqual({ state: 'fits' });
  });

  it('never goes round in circles, whatever the marks, when every offer is taken', () => {
    let seed = 1;
    const below = (n) => { seed = (seed * 48_271) % 2_147_483_647; return seed % n; };
    const SHAPES = [RIFLE, TWO, THREE, FOUR, ['Spade'], ['K98', 'Spade'], ['K98', 'K98', 'Knife'], ['BAR'], ['BAR', 'BAR', 'BAR']];
    const FACTS = [{}, WALL, HEADSHOT, { tag_kinds: ['noscope'] }, { tag_kinds: ['noscope', 'wallshot', 'headshot'] }];
    let offers = 0;
    for (let run = 0; run < 400; run += 1) {
      const list = Array.from({ length: 8 }, () => {
        const marked = below(60);
        return marks(marked, below(marked + 1) >> below(3), SHAPES[below(SHAPES.length)], FACTS[below(FACTS.length)]);
      }).flat();
      let now = { ...ticks(...DEFAULT_LIKELY.kinds), minKills: 2 + below(5) };
      // What the ticks play is worth more after each offer, so none is ever come back to.
      const worth = () => list.filter((s) => fitsLikely(s, now)).reduce((sum, s) => sum + (s.curation === 'Keep' ? 3 : -1), 0);
      const been = new Set();
      let last = null;
      for (;;) {
        const key = `${[...now.kinds].sort()}|${now.minKills}`;
        expect(been.has(key)).toBe(false);
        been.add(key);
        const learned = say(list, now);
        if (learned.state !== 'change') break;
        // Nor is an accepted offer the next one taken back.
        expect(last === 'lower' && learned.kind === 'kills' && learned.change !== 'lower').toBe(false);
        expect(last === 'raise' && learned.change === 'lower').toBe(false);
        last = learned.change;
        const before = worth();
        now = withChange(now, learned);
        expect(worth()).toBeGreaterThan(before);
        offers += 1;
      }
    }
    expect(offers).toBeGreaterThan(400);
  });

  it('is quiet for someone who keeps plain highlights as readily', () => {
    expect(say([...marks(40, 16, THREE), ...marks(20, 15, RIFLE, WALL), ...marks(30, 15, RIFLE)])).toEqual({ state: 'nothing' });
  });

  it('does not take a mark for a plain one when no scan said what it was', () => {
    const untold = marks(30, 15, RIFLE, { headshots: undefined });
    expect(say([...marks(40, 16, THREE), ...untold])).toEqual({ state: 'fits' });
  });

  it('counts a kind the library was told of', () => {
    const saved = marks(20, 15, RIFLE, { headshots: undefined, tag_kinds: ['noscope'] });
    expect(keptOf(saved, 'noscope', DEFAULT_LIKELY)).toEqual({ marked: 20, kept: 15 });
  });
});

describe('making an offered change', () => {
  it('changes only what it names, and keeps a kind a newer build added', () => {
    const now = ticks('kills', 'a_newer_kind');
    expect(withChange(now, { change: 'tick', kind: 'wallshot' }).kinds).toEqual(['kills', 'a_newer_kind', 'wallshot']);
    expect(withChange(now, { change: 'untick', kind: 'kills' }).kinds).toEqual(['a_newer_kind']);
    expect(withChange(now, { change: 'lower', kind: 'kills', minKills: 2 })).toEqual({ ...now, minKills: 2 });
  });
});
