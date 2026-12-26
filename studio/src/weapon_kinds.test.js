import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { isSniperRifle, weaponKind } from './weapon_kinds.js';

// The names a scan writes into a highlight's kills.
const NAMES = [...readFileSync(new URL('../../localizations/dod_studio_english.txt', import.meta.url), 'utf8')
  .matchAll(/^"weapon\.([a-z0-9]+)"\s+"([^"]+)"/gm)].map(([, key, name]) => ({ key, name }));

describe('weaponKind', () => {
  it('knows every weapon name the scan can write, but not "Unknown"', () => {
    expect(NAMES.length).toBeGreaterThan(30);
    expect(NAMES.filter(({ name }) => weaponKind(name) === null).map(({ key }) => key)).toEqual(['unknown']);
  });

  it('tells rifles, automatics, pistols, melee weapons, grenades and rockets apart', () => {
    expect(['K98', 'Scoped K98', 'Garand', 'Carbine'].map(weaponKind)).toEqual(['rifle', 'rifle', 'rifle', 'rifle']);
    expect(['MP40', 'BAR', 'FG42', 'Scoped FG42', '30 CAL'].map(weaponKind)).toEqual(Array(5).fill('automatic'));
    expect(['Colt', 'Spade', 'Stick', 'Bazooka'].map(weaponKind)).toEqual(['pistol', 'melee', 'grenade', 'rocket']);
  });

  it('reads a name with the old Weapon:: prefix or stray spaces, and no name as null', () => {
    expect(weaponKind('Weapon::K98')).toBe('rifle');
    expect(weaponKind(' Spade ')).toBe('melee');
    expect(weaponKind('')).toBeNull();
    expect(weaponKind(undefined)).toBeNull();
  });
});

describe('isSniperRifle', () => {
  it('is the bolt rifles with a scope, all named as the scan names them', () => {
    expect(NAMES.filter(({ name }) => isSniperRifle(name)).map(({ name }) => name).sort()).toEqual(['Scoped Enfield', 'Scoped K98', 'Springfield']);
    expect(['K98', 'Scoped FG42', '', undefined].some(isSniperRifle)).toBe(false);
  });
});
