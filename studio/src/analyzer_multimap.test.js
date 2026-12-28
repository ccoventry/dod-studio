import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demoSplitStatus: vi.fn(), demoRepairable: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));

const { firstMapKills, multiMapList, multiMapNotice } = await import('./analyzer_multimap.js');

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

describe('multiMapNotice', () => {
  const maps = ['dod_armory', 'dod_anzio'];

  it('says only the first map is used, and to split for the rest, until it is split', () => {
    const notice = multiMapNotice(maps, { split: false, files: [] });
    expect(notice.quiet).toBe(false);
    expect(notice.split).toBe(false);
    expect(notice.text).toContain('Only the first is analysed, and highlights and captures use it too.');
    expect(notice.text).toContain('Split it to use the rest.');
    expect(multiMapNotice(maps, null).quiet).toBe(false);
  });

  it('is a quiet line naming the split files once the maps were split next to it', () => {
    const notice = multiMapNotice(maps, { split: true, files: ['a_split1_armory.dem', 'a_split2_anzio.dem'] });
    expect(notice.quiet).toBe(true);
    expect(notice.text).toBe('This demo recorded 2 maps (dod_armory, dod_anzio) and was already split. This report covers the first.');
    expect(notice.title).toBe('Split next to it into: a_split1_armory.dem, a_split2_anzio.dem');
    expect(notice.text).not.toContain('Split it');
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

// #1938: a short warm-up on the first map, then the match after a map
// change, analyses to an empty report; the notice says why.
describe('multiMapNotice when the first map has no kills', () => {
  const maps = ['dod_armory', 'dod_armory', 'dod_armory'];

  it('says no one gets a kill on the first map, and keeps Split now', () => {
    const notice = multiMapNotice(maps, { split: false, files: [] }, 0);
    expect(notice).toEqual({
      split: false,
      quiet: false,
      text: 'This demo recorded 3 maps (dod_armory, dod_armory, dod_armory). Only the first is analysed, and no one '
        + 'gets a kill on it before the map change: everything after it is left out. Split it to use the rest.',
    });
  });

  it('is a warning, not a quiet line, once split, and points to the split demos', () => {
    const notice = multiMapNotice(maps, { split: true, files: ['a_dod_armory_3.dem'] }, 0);
    expect(notice.split).toBe(true);
    expect(notice.quiet).toBe(false);
    expect(notice.text).toBe('This demo recorded 3 maps (dod_armory, dod_armory, dod_armory) and was already split. '
      + 'This report covers only the first, where no one gets a kill: open the split demos for the rest.');
    expect(notice.title).toBe('Split next to it into: a_dod_armory_3.dem');
  });

  it('reads as before when the first map has kills, or the count is unknown', () => {
    const split = { split: true, files: ['a_dod_armory_3.dem'] };
    expect(multiMapNotice(maps, split, 4)).toMatchObject({ split: true, quiet: true, text: expect.stringContaining('This report covers the first.') });
    expect(multiMapNotice(maps, split, null).quiet).toBe(true);
    expect(multiMapNotice(maps, null, 4).text).toContain('Split it to use the rest.');
    expect(multiMapNotice(maps, null, 4).text).not.toContain('no one gets a kill');
  });
});

// Which maps a split keeps is native::demo_split_run::keep_at_least, tested there.
