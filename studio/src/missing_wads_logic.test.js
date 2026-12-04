import { describe, it, expect } from 'vitest';
import { groupByMap, reviewLeftOutLine, stillMissing, wadFromErrorText, wadProgressLine, wadsOf } from './missing_wads_logic.js';
import { STRINGS } from './strings.js';

const found = (demoName, mapName, wads) => ({ demoPath: `C:/d/${demoName}`, demoName, mapName, wads });

describe('the WADs a launch is missing (#1592)', () => {
  it('names each WAD once whatever its case, in the order first named', () => {
    expect(wadsOf([found('a.dem', 'dod_x', ['anjou2.wad', 'b.wad']), found('b.dem', 'dod_y', ['Anjou2.WAD', 'c.wad'])]))
      .toEqual(['anjou2.wad', 'b.wad', 'c.wad']);
    expect(wadsOf(null)).toEqual([]);
  });

  it('groups the demos by map, each once', () => {
    expect(groupByMap([found('a.dem', 'dod_x', ['w.wad']), found('b.dem', 'dod_y', ['v.wad']), found('c.dem', 'dod_x', ['w.wad']), found('a.dem', 'dod_x', ['w.wad'])]))
      .toEqual([{ map: 'dod_x', wads: ['w.wad'], demos: ['a.dem', 'c.dem'] }, { map: 'dod_y', wads: ['v.wad'], demos: ['b.dem'] }]);
  });

  it("Review's line names the demo, its map and the WAD when one is left out", () => {
    expect(reviewLeftOutLine([found('k4.dem', 'dod_anjou_a5', ['anjou2.wad'])]))
      .toBe(STRINGS.MAP_WADS.reviewLeftOut('k4.dem', 'dod_anjou_a5', ['anjou2.wad']));
    expect(reviewLeftOutLine([found('k4.dem', 'dod_anjou_a5', ['anjou2.wad'])])).toContain('anjou2.wad');
  });

  it("Review's line counts the demos and names every WAD when several are left out, and is null for none", () => {
    expect(reviewLeftOutLine([found('a.dem', 'dod_x', ['w.wad']), found('b.dem', 'dod_y', ['v.wad'])]))
      .toBe(STRINGS.MAP_WADS.reviewLeftOutMany({ count: 2, wads: ['w.wad', 'v.wad'], maps: ['dod_x', 'dod_y'], demos: ['a.dem', 'b.dem'] }));
    expect(reviewLeftOutLine([])).toBeNull();
  });

  it("Review's line for several demos names the demos and maps, the first three and a count of the rest (#1617)", () => {
    const line = reviewLeftOutLine([
      found('a.dem', 'dod_x', ['w.wad']), found('b.dem', 'dod_y', ['v.wad']),
      found('c.dem', 'dod_x', ['w.wad']), found('d.dem', 'dod_z', ['u.wad']), found('e.dem', 'dod_z', ['u.wad']),
    ]);
    expect(line).toContain('a.dem, b.dem, c.dem and 2 more');
    expect(line).not.toContain('d.dem');
    expect(line).toContain('dod_x, dod_y, dod_z');
  });

  it("Review's line names a file name once when two queued demos share it, and still counts both (#1617)", () => {
    const line = reviewLeftOutLine([found('a.dem', 'dod_x', ['w.wad']), found('a.dem', 'dod_x', ['w.wad'])]);
    expect(line).toContain('Left 2 demos out of the review (a.dem)');
  });

  it('reads the WAD out of the Fatal Error box and nothing out of any other box', () => {
    // What native::sys::dialogs' summary() sends for the box in #1592.
    expect(wadFromErrorText('The game showed an error box, "Fatal Error": WARNING: couldn\'t open anjou2.wad')).toBe('anjou2.wad');
    expect(wadFromErrorText("WARNING: couldn't open \\half-life\\dod\\De_Aztec.WAD\n")).toBe('De_Aztec.WAD');
    expect(wadFromErrorText('Fatal Error: Could not load library client.dll')).toBeNull();
    expect(wadFromErrorText("Error: couldn't open demo.dem")).toBeNull();
    expect(wadFromErrorText(undefined)).toBeNull();
  });

  it('counts a WAD as arrived only when its result has a source and no error', () => {
    const results = [
      { name: 'A.wad', source: 'mirror', error: null },
      { name: 'b.wad', source: null, error: 'not found' },
    ];
    expect(stillMissing(['a.wad', 'b.wad', 'c.wad'], results)).toEqual(['b.wad', 'c.wad']);
    expect(stillMissing(['a.wad'], undefined)).toEqual(['a.wad']);
  });

  it('the progress line says which WAD, of how many, and the bytes so far', () => {
    expect(wadProgressLine('a.wad', 1, 2, null)).toBe(STRINGS.MAP_WADS.gettingLine('a.wad', 1, 2, null));
    expect(wadProgressLine('a.wad', 1, 2, { wad: 'b.wad', index: 2, count: 2, done: 1024 * 1024, total: 2 * 1024 * 1024 }))
      .toBe('Getting b.wad (2 of 2): 1 of 2 MB');
  });
});
