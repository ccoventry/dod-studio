// The new look's words for today's texts on its Demos page (strings/demos_page.js,
// INSTEAD): each stands in for one that is there, and today's come back.
import { describe, it, expect } from 'vitest';
import { sayInstead } from './instead_words.js';
import { STRINGS } from './strings.js';

const { INSTEAD } = STRINGS.DEMOS_PAGE;
const swapped = Object.entries(INSTEAD).flatMap(([area, texts]) => Object.keys(texts).map((key) => [area, key]));
const texts = () => swapped.map(([area, key]) => STRINGS[area][key]);
const TICKS = swapped.filter(([, key]) => !['groupHeader', 'startedToast'].includes(key));
const said = (area, key) => {
  const text = STRINGS[area][key];
  return typeof text === 'function' ? text(2, '') : text;
};

describe('the Demos page\'s words in the new look', () => {
  it('say tick where today\'s say select, and today\'s are back after', () => {
    const today = texts();
    TICKS.forEach(([area, key]) => expect(said(area, key)).toMatch(/select/i));
    const back = sayInstead(INSTEAD);
    TICKS.forEach(([area, key]) => {
      expect(said(area, key)).toMatch(/tick/i);
      expect(said(area, key)).not.toMatch(/select/i);
    });
    back();
    expect(texts()).toEqual(today);
  });

  it('write a big number with commas, and a count of one as one', () => {
    const { groupHeader } = INSTEAD.WORKSPACE;
    const { startedToast } = INSTEAD.REVIEW;
    expect(groupHeader('dod_anzio', 1, 9327)).toBe('dod_anzio · 1 demo, 9,327 highlights');
    expect(startedToast(43053, false, 0)).toBe('Reviewing 43,053 highlights in Day of Defeat.');
    expect(startedToast(1, true, 1)).toBe('Reviewing 1 highlight in Day of Defeat (starting the game). 1 older highlight needs a rescan first.');
    expect(INSTEAD.MAIN.removeSelectedConfirm(1, '')).toBe('Remove 1 ticked demo from the queue?');
    expect(INSTEAD.MAIN.hiddenCheckedNote(1)).toBe(' (1 other ticked demo hidden by the search or the filters stays in the list)');
  });

  it('cut a player\'s many names in a heading, never its counts', () => {
    const heading = INSTEAD.WORKSPACE.groupHeader('an old name / '.repeat(20), 3, 12);
    expect(heading.length).toBeLessThan(115);
    expect(heading).toMatch(/… · 3 demos, 12 highlights$/);
  });
});
