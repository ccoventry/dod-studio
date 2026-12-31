// The new look's words for today's texts (highlights_side.js): every one is there to be
// swapped, none keeps a name the look took away, and today's come back.
import { describe, it, expect } from 'vitest';
import { sayInstead } from './instead_words.js';
import { STRINGS } from './strings.js';

const { INSTEAD } = STRINGS.HIGHLIGHTS_SIDE;
const swapped = Object.entries(INSTEAD).flatMap(([area, texts]) => Object.keys(texts).map((key) => [area, key]));
const texts = () => swapped.map(([area, key]) => STRINGS[area][key]);
const said = (text) => (typeof text === 'function' ? text(1, 'other.dem', 'D:/demos', false) : text);
const GONE = /Select All|Select\/deselect|Select highlight|Set Review back|highlights selected|Highlight Details|Highlights tab|View Match Telemetry|the Workspace|Last Batch/;

describe("the new look's words", () => {
  it.each(swapped)('%s.%s has one of today\'s texts to stand in for, which names something that look has not', (area, key) => {
    expect(said(STRINGS[area][key])).toMatch(GONE);
  });

  it('are said while on, and today\'s are back after, twice over', () => {
    const today = texts();
    for (let i = 0; i < 2; i += 1) {
      const back = sayInstead(INSTEAD);
      texts().forEach((text, n) => {
        expect(said(text)).not.toMatch(GONE);
        expect(text).not.toBe(today[n]);
      });
      back();
      expect(texts()).toEqual(today);
    }
  });

  // Both lists are in the catalog at once: the second to go on would keep the first's text as today's.
  it('and the Demos page\'s stand in for no text of each other\'s (part of #2273)', () => {
    const demos = Object.entries(STRINGS.DEMOS_PAGE.INSTEAD).flatMap(([area, keys]) => Object.keys(keys).map((key) => `${area}.${key}`));
    expect(demos.length).toBeGreaterThan(0);
    expect(swapped.map(([area, key]) => `${area}.${key}`).filter((name) => demos.includes(name))).toEqual([]);
  });

  it('write a big number with commas, and a count of one as one', () => {
    const S = STRINGS.HIGHLIGHTS_SIDE;
    expect(S.clipsFromHere(1200, false)).toContain('1,200 from this demo are there.');
    expect(S.clipsFromHere(1, true)).toContain('1 from this half is there.');
    expect(S.tickedAll(1200)).toContain('1,200 highlights');
    expect(S.answersInClips({ keeps: 1200, maybes: 1 })).toBe(' 1,200 Keeps and 1 Maybe are in Clips.');
    expect(S.answersInClips({ keeps: 0, maybes: 1 })).toBe(' 1 Maybe is in Clips.');
  });

  it('leave no Select All in what the cards say of the same highlight', () => {
    const back = sayInstead(INSTEAD);
    // The log's lines are for whoever reads the log, not for the page.
    const left = Object.entries(STRINGS.SAME_HIGHLIGHT).filter(([key, text]) => !key.endsWith('Log') && /Select All/.test(said(text)));
    back();
    expect(left.map(([key]) => key)).toEqual([]);
  });
});
