// Every text a look swaps in (an area's INSTEAD), said from the catalog as the app says
// it. One that asks the catalog for today's text gets itself there, and never ends;
// called straight from INSTEAD, before it is put in, it looks fine.
import { describe, it, expect } from 'vitest';
import { sayInstead } from './instead_words.js';
import { STRINGS } from './strings.js';

const looks = Object.entries(STRINGS).filter(([, area]) => area.INSTEAD);
const swapped = looks.flatMap(([look, { INSTEAD }]) => Object.entries(INSTEAD)
  .flatMap(([area, texts]) => Object.keys(texts).map((key) => [look, area, key])));

// What the texts take: a count, a name, a flag, or what a scan, a look or a check found,
// each with the ways of its own through a text. A way that none of them takes isn't seen:
// a text that takes something else gets its values here.
const VALUES = [
  0, 1, 2, 1204, 'a.dem', 'a long name '.repeat(12), '', true, false, null, [], {},
  { name: 'a.dem' }, { name: 'a.dem', back: 1 }, { name: 'a.dem', moved: 1 }, { back: 2, moved: 1, missing: 3 },
  { added: 2, rescanned: 1, unchanged: 1, leftOut: 1, replaced: 1 },
  { repair: 1 }, { repair: 1, split: 1, maps: 2, group: 1, camera: 1 },
];
const MORE = [0, 1, 1204, []];

/** How `text` ended for each set of values: it can't take them all, but one always. */
function endings(text) {
  return new Set(VALUES.flatMap((a) => VALUES.flatMap((b) => MORE.map((c) => {
    try {
      text(a, b, c, c);
      return 'said';
    } catch (err) {
      return /call stack/i.test(err.message) ? 'never ends' : 'not for this text';
    }
  }))));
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
