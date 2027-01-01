import { describe, it, expect } from 'vitest';
import { highlightTags, highlightTagsHtml, FAST_RUN_SECONDS, LONE_ROUND_SECONDS, SNIPE_UNITS, FLICK_DEGREES, FLICK_PEAK, FLICK_ONE_MOTION } from './highlight_tags.js';
import { STRINGS } from './strings.js';

/** A highlight from `[time, weapon]` pairs, its Kill Range the whole life.
 *  Kills at one time are on one tick, as a scan writes them. */
const streak = (kills, extra = {}) => ({
  kills: kills.map(([time, weapon]) => [Math.round(time * 100), time, weapon]), start_index: 0, end_index: kills.length - 1, ...extra,
});
const tagTexts = (s) => highlightTags(s).map(({ label, count }) => (count > 1 ? STRINGS.HIGHLIGHT_TAGS.counted(label, count) : label));

/** A scan's `shots` entry: a lone round from far off, unzoomed. */
const shot = (extra = {}) => ({ zoomed: false, quiet_before: 10, quiet_after: 10, distance: 1200, ...extra });

describe('double and triple kills', () => {
  it('are one rifle or pistol bullet killing two or three players on one tick', () => {
    expect(tagTexts(streak([[60, 'K98'], [60, 'K98']]))).toEqual(['Double kill']);
    expect(tagTexts(streak([[60, 'Scoped K98'], [60, 'Scoped K98'], [60, 'Scoped K98']]))).toEqual(['Triple kill']);
    expect(tagTexts(streak([[60, 'Colt'], [60, 'Colt']]))).toEqual(['Double kill', 'Pistol ×2']);
  });

  it('count each semi-automatic rifle shot that did it', () => {
    expect(tagTexts(streak([[60, 'Garand'], [60, 'Garand'], [70, 'Garand'], [70, 'Garand']]))).toEqual(['Double kill ×2']);
  });

  it('are not two quick shots', () => {
    expect(tagTexts(streak([[60, 'Garand'], [60.38, 'Garand']]))).toEqual(['Fast 2K']);
    expect(tagTexts(streak([[60, 'Carbine'], [60.1, 'Carbine']]))).toEqual(['Fast 2K']);
  });

  it('are never given to an automatic weapon or an unknown one', () => {
    expect(tagTexts(streak([[60, 'MG42'], [60, 'MG42']]))).toEqual(['Fast 2K']);
    expect(tagTexts(streak([[60, 'Scoped FG42'], [60, 'Scoped FG42']]))).toEqual(['Fast 2K']);
    expect(tagTexts(streak([[60, 'Unknown'], [60, 'Unknown']]))).toEqual(['Fast 2K']);
  });

  it('go to an automatic only when the demo shows one round leaving the clip', () => {
    const bar = (shots) => tagTexts(streak([[60, 'BAR'], [60, 'BAR']], { shots }));
    const near = shot({ distance: 100, quiet_before: 0.1 });
    // The second round reported a packet late.
    const late = shot({ quiet_after: 0.05 });
    expect(bar([late, late])).toEqual(['Fast 2K']);
    expect(bar([near, near])).toEqual(['Double kill']);
    // Two rounds reported at once.
    const two = shot({ quiet_before: 0, quiet_after: 0 });
    expect(bar([two, two])).toEqual(['Fast 2K']);
    expect(bar([null, null])).toEqual(['Fast 2K']);
  });

  it('are not kills on different ticks that a stopped clock gives one time, and those are not fast either', () => {
    const stopped = { ...streak([[60, 'K98'], [60, 'K98'], [60, 'K98']]), kills: [[100, 60, 'K98'], [600, 60, 'K98'], [1400, 60, 'K98']] };
    expect(tagTexts(stopped)).toEqual([]);
    // Two ticks at one time inside a run that does move: a hitch, still one run.
    const hitch = { ...stopped, kills: [[50, 59.5, 'MP40'], [100, 60, 'MP40'], [102, 60, 'MP40'], [150, 60.5, 'MP40']], end_index: 3 };
    expect(tagTexts(hitch)).toEqual(['Fast 4K']);
  });

  it('take the same weapon for both kills', () => {
    expect(tagTexts(streak([[60, 'K98'], [60, 'Stick']]))).toEqual(['Fast 2K', 'Grenade']);
  });

  it('list each size once, the biggest first', () => {
    expect(tagTexts(streak([[10, 'K98'], [10, 'K98'], [20, 'K98'], [20, 'K98'], [20, 'K98']]))).toEqual(['Triple kill', 'Double kill']);
  });

  it('name four by one shot too, and a rocket\'s', () => {
    expect(tagTexts(streak(Array(4).fill([60, 'Bazooka'])))).toEqual(['4K in one shot']);
  });
});

describe('wallshots and corner shots', () => {
  const garands = (...through) => streak(through.map((_, i) => [60 + i * 10, 'Garand']), { through });

  it('are told from what the scan says the bullet went through', () => {
    expect(tagTexts(garands('wall'))).toEqual(['Wallshot']);
    expect(tagTexts(garands('corner'))).toEqual(['Corner shot']);
    expect(tagTexts(garands('wall', null, 'corner', 'wall'))).toEqual(['Wallshot ×2', 'Corner shot']);
  });

  it('need the scan to say so: nothing for no map, or an older scan', () => {
    expect(tagTexts(garands(null))).toEqual([]);
    expect(tagTexts(streak([[60, 'Garand']]))).toEqual([]);
  });

  it('count one bullet once, a wall over a corner and either over nothing', () => {
    const double = (...through) => tagTexts(streak([[60, 'K98'], [60, 'K98']], { through }));
    expect(double('wall', 'wall')).toEqual(['Double kill', 'Wallshot']);
    expect(double(null, 'wall')).toEqual(['Double kill', 'Wallshot']);
    expect(double('wall', null)).toEqual(['Double kill', 'Wallshot']);
    expect(double('corner', 'wall')).toEqual(['Double kill', 'Wallshot']);
    expect(double('wall', 'corner')).toEqual(['Double kill', 'Wallshot']);
    expect(double('corner', null)).toEqual(['Double kill', 'Corner shot']);
  });

  it('follow the Kill Range', () => {
    expect(tagTexts({ ...garands('wall', 'corner'), start_index: 1 })).toEqual(['Corner shot']);
  });
});

describe('a noscope', () => {
  const noscope = (weapon, fired) => tagTexts(streak([[60, weapon]], { shots: [fired] }));

  it('is a sniper rifle\'s kill out of its scope, at any range', () => {
    for (const weapon of ['Scoped K98', 'Springfield', 'Scoped Enfield']) expect(noscope(weapon, shot({ distance: 50 }))).toEqual(['Noscope']);
  });

  it('is not one through the scope, one the demo can\'t tell, or a gun with no scope to skip', () => {
    expect(noscope('Springfield', shot({ zoomed: true }))).toEqual([]);
    expect(noscope('Springfield', shot({ zoomed: null }))).toEqual([]);
    expect(noscope('Springfield', null)).toEqual([]);
    expect(noscope('K98', shot())).toEqual([]);
    expect(noscope('Scoped FG42', shot({ distance: 50 }))).toEqual([]);
  });

  it('counts a double kill\'s bullet once', () => {
    expect(tagTexts(streak([[60, 'Springfield'], [60, 'Springfield'], [90, 'Springfield']], { shots: [shot(), shot(), shot()] }))).toEqual(['Double kill', 'Noscope ×2']);
  });
});

describe('a flick', () => {
  /** The kill of a view that turned `degrees` into the shot, all of it at the end. */
  const turned = (degrees, extra = {}) => shot({ zoomed: true, turn: { degrees, degrees_longer: degrees, peak: 400, ...extra } });
  const tagged = (weapon, fired) => tagTexts(streak([[10, weapon]], { shots: [fired] }));

  it('is a rifle or sniper rifle kill after a big, fast turn, and says it is a work in progress', () => {
    for (const weapon of ['K98', 'Garand', 'Scoped K98', 'Springfield']) expect(tagged(weapon, turned(30))).toEqual(['Flick (WIP)']);
    expect(highlightTags(streak([[10, 'K98']], { shots: [turned(30)] }))[0].title).toMatch(/^Work in progress/);
  });

  it('takes the turn, the speed and the one motion, each at its cutoff', () => {
    const at = { peak: FLICK_PEAK, degrees_longer: FLICK_DEGREES / FLICK_ONE_MOTION - 0.1 };
    expect(tagged('K98', turned(FLICK_DEGREES, at))).toEqual(['Flick (WIP)']);
    expect(tagged('K98', turned(FLICK_DEGREES - 0.1, at))).toEqual([]);
    expect(tagged('K98', turned(FLICK_DEGREES, { ...at, peak: FLICK_PEAK - 1 }))).toEqual([]);
    expect(tagged('K98', turned(FLICK_DEGREES, { ...at, degrees_longer: FLICK_DEGREES / FLICK_ONE_MOTION + 0.1 }))).toEqual([]);
  });

  it('is no other gun\'s, and nothing where the scan doesn\'t say how the view turned', () => {
    expect(tagged('BAR', turned(30, { quiet_before: 0.1 }))).not.toContain('Flick (WIP)');
    expect(tagged('Luger', turned(30))).not.toContain('Flick (WIP)');
    expect(tagged('Knife', turned(30))).toEqual(['Melee']);
    for (const fired of [null, shot({ zoomed: true }), shot({ zoomed: true, turn: null })]) expect(tagged('K98', fired)).toEqual([]);
  });

  it('comes after a noscope, and counts a double kill\'s bullet once', () => {
    const noscope = { ...turned(30), zoomed: false };
    expect(tagTexts(streak([[10, 'Springfield'], [10, 'Springfield'], [20, 'Springfield']], { shots: [noscope, noscope, turned(20)] })))
      .toEqual(['Double kill', 'Noscope', 'Flick (WIP) ×2']);
  });

  it('follows the Kill Range', () => {
    const kills = streak([[10, 'K98'], [20, 'K98']], { shots: [turned(30), turned(3)] });
    expect(tagTexts(kills)).toEqual(['Flick (WIP)']);
    expect(tagTexts({ ...kills, start_index: 1 })).toEqual([]);
  });
});

describe('a one-bullet snipe', () => {
  const snipe = (weapon, fired) => tagTexts(streak([[60, weapon]], { shots: [fired] }));

  it('names the gun: an automatic or a pistol that fired once, from a distance', () => {
    expect(snipe('BAR', shot())).toEqual(['BAR snipe']);
    expect(snipe('STG44', shot())).toEqual(['STG snipe']);
    expect(snipe('Luger', shot())).toEqual(['Luger snipe', 'Pistol']);
    expect(snipe('MP40', shot({ quiet_before: LONE_ROUND_SECONDS, quiet_after: LONE_ROUND_SECONDS, distance: SNIPE_UNITS }))).toEqual(['MP40 snipe']);
  });

  it('is not a burst, tap-firing, a close kill or one the demo can\'t tell', () => {
    expect(snipe('BAR', shot({ quiet_before: 0.2 }))).toEqual([]);
    expect(snipe('BAR', shot({ quiet_after: 1.4 }))).toEqual([]);
    expect(snipe('BAR', shot({ distance: 599 }))).toEqual([]);
    expect(snipe('BAR', shot({ distance: null }))).toEqual([]);
    expect(snipe('BAR', shot({ quiet_before: null, quiet_after: null }))).toEqual([]);
    expect(snipe('BAR', null)).toEqual([]);
  });

  it('takes the farther victim\'s distance when the bullet killed two', () => {
    const both = (...distances) => tagTexts(streak([[60, 'BAR'], [60, 'BAR']], { shots: distances.map((distance) => shot({ distance })) }));
    expect(both(null, 900)).toEqual(['Double kill', 'BAR snipe']);
    expect(both(900, 100)).toEqual(['Double kill', 'BAR snipe']);
    expect(both(null, 100)).toEqual(['Double kill']);
  });

  it('is never a rifle\'s: one bullet is how a rifle kills', () => {
    expect(snipe('K98', shot())).toEqual([]);
    expect(snipe('Garand', shot())).toEqual([]);
  });

  it('gets a tag per gun, and reads the shot of the kill in the Kill Range', () => {
    const s = streak([[10, 'BAR'], [60, 'BAR'], [90, 'Colt']], { shots: [null, shot(), shot()] });
    expect(tagTexts(s)).toEqual(['BAR snipe', 'Colt snipe', 'Pistol']);
    expect(tagTexts({ ...s, start_index: 2 })).toEqual(['Colt snipe', 'Pistol']);
    expect(tagTexts({ ...s, end_index: 0 })).toEqual([]);
  });
});

describe('a grenade that kills several', () => {
  it('has its own tag beside the grenade count', () => {
    expect(tagTexts(streak([[60, 'Stick'], [60, 'Stick']]))).toEqual(['Grenade double', 'Grenade ×2']);
    expect(tagTexts(streak([[60, 'Grenade'], [60, 'Grenade'], [60, 'Grenade']]))).toEqual(['Grenade triple', 'Grenade ×3']);
  });

  it('is not two grenades', () => {
    expect(tagTexts(streak([[60, 'Stick'], [63, 'Stick']]))).toEqual(['Grenade ×2']);
  });
});

describe('fast kills', () => {
  it('are the longest run with each kill within the window of the one before', () => {
    const at = (...times) => streak(times.map((t) => [t, 'MP40']));
    expect(tagTexts(at(10, 10 + FAST_RUN_SECONDS))).toEqual(['Fast 2K']);
    expect(tagTexts(at(10, 11.6))).toEqual([]);
    expect(tagTexts(at(10, 11, 12, 13, 14))).toEqual(['Fast 5K']);
    expect(tagTexts(at(10, 11, 20, 21, 22))).toEqual(['Fast 3K']);
    expect(tagTexts(at(10, 11, 20, 21))).toEqual(['Fast 2K ×2']);
  });

  it('take two shots, but count every kill of the run', () => {
    expect(tagTexts(streak([[60, 'K98'], [60, 'K98']]))).toEqual(['Double kill']);
    expect(tagTexts(streak([[60, 'K98'], [60, 'K98'], [61.4, 'Luger']]))).toEqual(['Double kill', 'Fast 3K', 'Pistol']);
  });

  it('read the kills in time order, whatever order the scan kept them in', () => {
    expect(tagTexts(streak([[61, 'MP40'], [60, 'MP40']]))).toEqual(['Fast 2K']);
  });
});

describe('the other tags', () => {
  it('name grenades, melee weapons, pistols, headshots and the flags, in one order', () => {
    const s = streak([[10, 'Knife'], [20, 'Luger'], [30, 'Stick'], [40, 'K98']], {
      headshots: ['no', 'yes', 'no', 'yes'], flag_tags: [['cleared_flag'], [], ['while_capping'], ['cleared_flag']],
    });
    expect(tagTexts(s)).toEqual(['2 HS', 'Grenade', 'Melee', 'Pistol', 'Capping', 'Cleared the flag ×2']);
  });

  it('say nothing of a headshot the demo can\'t tell, but the tooltip does when there is a tag', () => {
    expect(highlightTags(streak([[10, 'K98']], { headshots: ['unknown'] }))).toEqual([]);
    const title = (headshots) => highlightTags(streak([[10, 'K98'], [20, 'K98']], { headshots }))[0].title;
    expect(title(['yes', 'unknown'])).toMatch(/For 1 more of the kills the demo can't say/);
    expect(title(['yes', 'no'])).not.toMatch(/can't say/);
  });

  it('never name a wall shot, a long shot or a streak', () => {
    expect(tagTexts(streak([[10, 'K98'], [20, 'K98'], [30, 'K98'], [40, 'K98'], [50, 'K98'], [60, 'K98']]))).toEqual([]);
  });
});

describe('the Kill Range', () => {
  const s = streak([[10, 'Knife'], [60, 'K98'], [60, 'K98'], [90, 'Luger']]);

  it('decides which kills count', () => {
    expect(tagTexts(s)).toEqual(['Double kill', 'Melee', 'Pistol']);
    expect(tagTexts({ ...s, start_index: 1, end_index: 2 })).toEqual(['Double kill']);
    expect(tagTexts({ ...s, start_index: 2, end_index: 3 })).toEqual(['Pistol']);
  });

  it('is held to the kills there are', () => {
    expect(tagTexts({ ...s, start_index: 9, end_index: 12 })).toEqual(['Pistol']);
  });
});

describe('a highlight with nothing to tag', () => {
  it('has no tags and no tag row', () => {
    const missing = [null, undefined, {}, { kills: [] }, { kills: [{ weapon: 'K98' }], start_index: 0, end_index: 0 }];
    missing.forEach((s) => {
      expect(highlightTags(s)).toEqual([]);
      expect(highlightTagsHtml(s)).toBe('');
    });
  });
});

describe('highlightTagsHtml', () => {
  it('draws each tag with its reason as the tooltip, the flag ones marked', () => {
    const html = highlightTagsHtml(streak([[60, 'K98'], [60, 'K98']], { flag_tags: [['while_capping'], []] }));
    const chips = [...html.matchAll(/<li class="([^"]*)" data-tag="([a-z_]+)" title="([^"]+)">([^<]*)<\/li>/g)].map((m) => m.slice(1));
    expect(chips.map(([cls, id, , text]) => [cls, id, text])).toEqual([
      ['highlight-tag', 'multi_kill', 'Double kill'],
      ['highlight-tag highlight-tag-flag', 'while_capping', 'Capping'],
    ]);
    expect(chips[0][2]).toMatch(/^One bullet \(or one rocket\) killed two players/);
  });
});
