import { describe, it, expect } from 'vitest';
import { DEFAULT_LIKELY } from './likely_keeps.js';
import { keptOf, learnedFrom, markedHighlights, withChange } from './likely_keeps_learning.js';

let nextTick = 0;
/** `marked` highlights with these kills, `kept` of them Keep and the rest Skip. Every number here is made up. */
const marks = (marked, kept, weapons, extra = {}) => Array.from({ length: marked }, (_, i) => ({
  steam_id: '1', curation: i < kept ? 'Keep' : 'Skip', headshots: weapons.map(() => 'no'),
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
    expect(keptOf([...both, ...small], 'kills', DEFAULT_LIKELY)).toEqual({ marked: 20, kept: 20 });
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
