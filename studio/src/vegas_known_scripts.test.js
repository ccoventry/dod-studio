import { describe, it, expect } from 'vitest';
import { createVegasKnownScripts } from './vegas_known_scripts.js';

const KEY = 'dodstudio.vegasScripts.knownIds';

/** A localStorage stand-in: getItem / setItem over a Map. */
function fakeStorage(initial = {}) {
  const items = new Map(Object.entries(initial));
  return {
    getItem: (k) => (items.has(k) ? items.get(k) : null),
    setItem: (k, v) => { items.set(k, String(v)); },
  };
}

describe('the VEGAS scripts the user has been shown (#2067)', () => {
  it('starts with the two older scripts when nothing is stored yet', () => {
    expect(createVegasKnownScripts(fakeStorage()).ids()).toEqual(['nameplates', 'relink_clips']);
  });

  it('remembers scripts for the next start, beside the ones it knew', () => {
    const storage = fakeStorage();
    createVegasKnownScripts(storage).remember([{ id: 'nameplates' }, { id: 'kill_markers' }]);
    expect(createVegasKnownScripts(storage).ids()).toEqual(['nameplates', 'relink_clips', 'kill_markers']);
  });

  it('falls back to the older scripts when the stored list is not a list', () => {
    expect(createVegasKnownScripts(fakeStorage({ [KEY]: '{not json' })).ids()).toEqual(['nameplates', 'relink_clips']);
    expect(createVegasKnownScripts(fakeStorage({ [KEY]: '{}' })).ids()).toEqual(['nameplates', 'relink_clips']);
  });

  it.each([
    ['cannot be read', { getItem: () => { throw new Error('denied'); }, setItem: () => { throw new Error('denied'); } }],
    ['is not there', null],
  ])('starts with the older scripts and still remembers when storage %s', (_name, storage) => {
    const known = createVegasKnownScripts(storage);
    expect(known.ids()).toEqual(['nameplates', 'relink_clips']);
    known.remember([{ id: 'kill_markers' }]);
    expect(known.ids()).toContain('kill_markers');
  });

  it('holds what it was told until Studio closes when storage cannot be written, rather than failing', () => {
    const storage = { getItem: () => null, setItem: () => { throw new Error('quota'); } };
    const known = createVegasKnownScripts(storage);
    known.remember([{ id: 'kill_markers' }]);
    expect(known.ids()).toContain('kill_markers');
  });
});
