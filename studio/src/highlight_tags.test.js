import { describe, it, expect } from 'vitest';
import { highlightTags, highlightTagsHtml, FAST_RUN_SECONDS } from './highlight_tags.js';
import { STRINGS } from './strings.js';

/** A highlight from `[time, weapon]` pairs, its Kill Range the whole life.
 *  Kills at one time are on one tick, as a scan writes them. */
const streak = (kills, extra = {}) => ({
  kills: kills.map(([time, weapon]) => [Math.round(time * 100), time, weapon]), start_index: 0, end_index: kills.length - 1, ...extra,
});
const tagTexts = (s) => highlightTags(s).map(({ label, count }) => (count > 1 ? STRINGS.HIGHLIGHT_TAGS.counted(label, count) : label));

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
