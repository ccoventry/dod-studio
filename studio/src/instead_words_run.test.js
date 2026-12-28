// Every text a look swaps in (an area's INSTEAD), said from the catalog as the app says
// it. One that asks the catalog for today's text gets itself there, and never ends;
// called straight from INSTEAD, before it is put in, it looks fine.
import { describe, it, expect } from 'vitest';
import { sayInstead } from './instead_words.js';
import { STRINGS } from './strings.js';

const looks = Object.entries(STRINGS).filter(([, area]) => area.INSTEAD);
const swapped = looks.flatMap(([look, { INSTEAD }]) => Object.entries(INSTEAD)
  .flatMap(([area, texts]) => Object.keys(texts).map((key) => [look, area, key])));

// What the texts take: a count, a name, a flag, or what a look or a check found. One
// demo by name and many kinds at once are ways of their own through some texts.
const VALUES = [
  0, 1, 2, 1204, 'a.dem', '', true, false, null, [], {},
  { name: 'a.dem' }, { name: 'a.dem', back: 1 }, { back: 2, moved: 1, missing: 3 },
  { repair: 1 }, { repair: 1, split: 1, maps: 2, group: 1, camera: 1 },
];

/** How `text` ended for each pair of values: it can't take them all, but one always. */
function endings(text) {
  return new Set(VALUES.flatMap((a) => VALUES.map((b) => {
    try {
      text(a, b, 1, 1);
      return 'said';
    } catch (err) {
      return err instanceof RangeError ? 'never ends' : 'not for this text';
    }
  })));
}

describe('a look\'s texts, once in the catalog', () => {
  it('are found', () => expect(looks.length).toBeGreaterThan(0));

  it.each(swapped)('%s: %s.%s is said, and doesn\'t ask itself', (look, area, key) => {
    const back = sayInstead(STRINGS[look].INSTEAD);
    const text = STRINGS[area][key];
    const ended = typeof text === 'function' ? endings(text) : new Set(['said']);
    back();
    expect(ended).toContain('said');
    expect(ended).not.toContain('never ends');
  });
});
