import { readFileSync } from 'node:fs';
import { describe, it, expect } from 'vitest';
import { firstMapKills, mapNames, multiMapList } from './several_maps.js';
import { STRINGS as WEB } from '../../web-analyzer/www/strings.js';

describe('multiMapList', () => {
  it('lists the maps of a demo that recorded two or more', () => {
    expect(multiMapList({ state: { signon_maps: ['dod_lennon2', 'dod_lennon2'] } }))
      .toEqual(['dod_lennon2', 'dod_lennon2']);
  });

  it('is null for one map, and for an older cache entry with no list', () => {
    expect(multiMapList({ state: { signon_maps: ['dod_anzio'] } })).toBeNull();
    expect(multiMapList({ state: {} })).toBeNull();
    expect(multiMapList(null)).toBeNull();
  });
});

describe('firstMapKills', () => {
  const streak = (n) => ({ kills: Array.from({ length: n }, () => [{}, 'garand', '1']) });

  it('adds up every player\'s highlight kills', () => {
    const report = { state: { players: [{ kill_streaks: [streak(2), streak(0)] }, { kill_streaks: [streak(3)] }, {}] } };
    expect(firstMapKills(report)).toBe(5);
  });

  it('is 0 for players with no kills, and null with no player list', () => {
    expect(firstMapKills({ state: { players: [{ kill_streaks: [streak(0)] }] } })).toBe(0);
    expect(firstMapKills({ state: { players: [] } })).toBe(0);
    expect(firstMapKills({ state: {} })).toBeNull();
    expect(firstMapKills(null)).toBeNull();
  });
});

describe('mapNames', () => {
  it('names each map, and one loaded again and again only once', () => {
    expect(mapNames(['dod_anzio', 'dod_flash'])).toBe('dod_anzio, dod_flash');
    expect(mapNames(['dod_anzio', 'dod_flash', 'dod_flash'])).toBe('dod_anzio, dod_flash, dod_flash');
    expect(mapNames(['dod_anzio', 'dod_anzio', 'dod_anzio'])).toBe('dod_anzio each time');
    expect(mapNames(['dod_anzio'])).toBe('dod_anzio');
  });
});

describe("the web analyzer's notice", () => {
  it('names the maps, and says when no one gets a kill on the first (#1938)', () => {
    expect(WEB.severalMaps(['dod_anzio', 'dod_flash'], false)).toBe('This demo recorded 2 maps (dod_anzio, dod_flash). '
      + 'This report covers only the first. The DoD Studio app can split it into one demo per map.');
    expect(WEB.severalMaps(['dod_anzio', 'dod_anzio'], true)).toBe('This demo recorded 2 maps (dod_anzio each time). '
      + 'This report covers only the first, where no one gets a kill. The DoD Studio app can split it into one demo per map.');
  });
});

it('imports nothing: the web analyzer bundles it, and Tauri has no place there (#238)', () => {
  expect(readFileSync(new URL('./several_maps.js', import.meta.url), 'utf8')).not.toMatch(/^import /m);
});
