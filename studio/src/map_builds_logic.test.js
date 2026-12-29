import { describe, it, expect } from 'vitest';
import { addLibraryUse, addOutcome, buildKey, buildText, fileName } from './map_builds_logic.js';
import { STRINGS } from './strings.js';

describe('map builds on the Maps needed banner (#1547)', () => {
  it('writes a build as the 8 hex digits its file is named by', () => {
    expect(buildText(0x61e9d38d)).toBe('61e9d38d');
    expect(buildText(0x0c32)).toBe('00000c32');
    expect(buildText(null)).toBe('?');
  });

  it('takes the file name from either kind of path', () => {
    expect(fileName('C:\\g\\dod\\maps\\dod_armory_b5.61e9d38d.bsp.bak')).toBe('dod_armory_b5.61e9d38d.bsp.bak');
    expect(fileName('D:/x/dod_x.bsp')).toBe('dod_x.bsp');
    expect(fileName('dod_x.bsp')).toBe('dod_x.bsp');
  });

  it('groups the demos playing on a library build by map and build, each demo once', () => {
    const uses = new Map();
    addLibraryUse(uses, 'dod_x', 2, 'a.dem');
    addLibraryUse(uses, 'dod_x', 2, 'a.dem');
    addLibraryUse(uses, 'dod_x', 3, 'b.dem');
    expect([...uses.values()]).toEqual([
      { key: buildKey('dod_x', 2), mapName: 'dod_x', checksum: 2, demos: ['a.dem'] },
      { key: buildKey('dod_x', 3), mapName: 'dod_x', checksum: 3, demos: ['b.dem'] },
    ]);
  });

  it('counts the demos on the note in plain words', () => {
    expect(STRINGS.MAP_BUILDS.libraryNote('dod_x', '61e9d38d', 1)).toBe(
      "dod_x: 1 demo plays on build 61e9d38d from DoD Studio's map builds when DoD Studio starts the game for it"
    );
    expect(STRINGS.MAP_BUILDS.libraryNote('dod_x', '61e9d38d', 3)).toContain('3 demos play');
  });

  it('says an added build helps the demos only when it is the one they want', () => {
    expect(addOutcome({ checksum: 2 }, 2)).toBe('matches');
    expect(addOutcome({ checksum: 3 }, 2)).toBe('other');
    expect(addOutcome({ checksum: 3 }, null)).toBe('other');
  });
});
