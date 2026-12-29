import { describe, it, expect } from 'vitest';
import { DEFAULT_LIKELY, fitsLikely, isLikelyKind, LIKELY_KINDS, tagKindsOf, tickedKinds } from './likely_keeps.js';
import { buildReviewQueue, countForReview, REVIEW_COVERS } from './review_queue.js';

/** A highlight with a kill per weapon, ten seconds apart. */
const highlight = (weapons, extra = {}) => ({
  player_index: 1, target_player: 'Player', kills: weapons.map((w, i) => [i * 1000, i * 10, w]),
  viewdemo_times: weapons.map((_w, i) => i * 10), start_index: 0, end_index: weapons.length - 1, ...extra,
});
const only = (...kinds) => ({ ...DEFAULT_LIKELY, kinds });
const kindsOf = (s, ticks = DEFAULT_LIKELY) => LIKELY_KINDS.filter((kind) => isLikelyKind(s, kind, ticks));

describe('the kinds of a highlight', () => {
  it('are told from its kills, its weapons and what the scan kept of each shot', () => {
    expect(kindsOf(highlight(['Garand', 'Garand', 'Garand']))).toEqual(['kills']);
    expect(kindsOf(highlight(['Garand', 'Spade']))).toEqual(['melee']);
    expect(kindsOf(highlight(['BAR']))).toEqual(['weapon']);
    expect(kindsOf(highlight(['K98', 'K98'], { through: [null, 'wall'], headshots: ['yes', 'unknown'] }))).toEqual(['wallshot', 'headshot']);
    expect(kindsOf(highlight(['K98'], { through: ['corner'], headshots: ['unknown'] }))).toEqual([]);
  });

  it('call a kill a noscope only when the demo says the scope was off', () => {
    const scoped = (zoomed) => kindsOf(highlight(['Scoped K98'], { shots: [{ zoomed }] }));
    expect(scoped(false)).toEqual(['noscope']);
    expect(scoped(true)).toEqual([]);
    expect(scoped(null)).toEqual([]);
    expect(kindsOf(highlight(['Scoped K98'], { shots: [null] }))).toEqual([]);
  });

  it('go by the whole highlight, whatever its Kill Range', () => {
    expect(fitsLikely(highlight(['K98', 'K98', 'K98'], { end_index: 0 }), only('kills'))).toBe(true);
  });

  it('follow the kills number and the weapon', () => {
    expect(fitsLikely(highlight(['K98', 'K98']), { ...only('kills'), minKills: 2 })).toBe(true);
    expect(fitsLikely(highlight(['Weapon::Garand']), { ...only('weapon'), weapon: 'Garand' })).toBe(true);
  });

  it('play nothing with no tick, or only one a newer build knows', () => {
    const many = highlight(['K98', 'K98', 'K98', 'Spade']);
    expect(fitsLikely(many, only())).toBe(false);
    expect(fitsLikely(many, only('a_newer_kind'))).toBe(false);
    expect(tickedKinds(only('a_newer_kind'))).toEqual([]);
    expect(tickedKinds(only('melee', 'a_newer_kind', 'kills'))).toEqual(['kills', 'melee']);
  });

  it('are kept for the library only when a scan can tell them', () => {
    const scanned = { headshots: ['no'], shots: [null], through: [null] };
    expect(tagKindsOf(highlight(['K98'], scanned))).toEqual([]);
    // An older scan kept some of it only: a noscope there would read as none.
    ['headshots', 'shots', 'through'].forEach((fact) => expect(tagKindsOf(highlight(['K98'], { ...scanned, [fact]: [] }))).toBeNull());
    expect(tagKindsOf(highlight(['K98'], { headshots: ['no'] }))).toBeNull();
    expect(tagKindsOf({ tag_kinds: ['headshot'] })).toEqual(['headshot']);
  });
});

describe('a review that plays Likely Keeps', () => {
  const demo = {
    path: 'a.dem', is_pov: true,
    streaks: [highlight(['K98', 'K98', 'K98']), highlight(['Spade'], { curation: 'Skip' }), highlight(['Knife']), highlight(['K98'])],
  };
  const played = (how) => buildReviewQueue([demo], ['a.dem'], REVIEW_COVERS.LIKELY, null, how).highlights.map((h) => h.kills.length + h.kills[0].weapon);

  it('takes the unmarked highlights its ticks fit, and counts the same ones', () => {
    expect(played({})).toEqual(['3K98', '1Knife']);
    expect(played({ likely: only('kills') })).toEqual(['3K98']);
    expect(countForReview([demo], ['a.dem'], { covers: REVIEW_COVERS.LIKELY })).toBe(2);
    expect(countForReview([demo], ['a.dem'], { covers: REVIEW_COVERS.LIKELY, likely: only() })).toBe(0);
  });

  it('leaves out one whose answer shows on it from another copy', () => {
    expect(played({ markOf: (s) => (s.kills.length === 3 ? 'Keep' : s.curation) })).toEqual(['1Knife']);
  });

  it('plays of an HLTV demo only the players the HLTV box picked, and counts the same', () => {
    const three = ['K98', 'K98', 'K98'];
    const hltv = { path: 'h.dem', is_pov: false, streaks: [highlight(three, { steam_id: '1' }), highlight(three, { steam_id: '2' }), highlight(['K98'], { steam_id: '1' })] };
    const hltvPlayers = [{ id: '1', name: 'Player' }];
    const queue = buildReviewQueue([demo, hltv], ['a.dem', 'h.dem'], REVIEW_COVERS.LIKELY, hltvPlayers, {});
    expect(queue.highlights.map((h) => h.demo)).toEqual(['a.dem', 'a.dem', 'h.dem']);
    expect(countForReview([demo, hltv], ['a.dem', 'h.dem'], { covers: REVIEW_COVERS.LIKELY, hltvPlayers })).toBe(3);
  });

  it('leaves the rest for Unmarked', () => {
    expect(countForReview([demo], ['a.dem'], { covers: REVIEW_COVERS.UNMARKED })).toBe(3);
  });
});
