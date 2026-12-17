import { describe, it, expect } from 'vitest';
import { playerQuery, defaultFolders, withoutNested, rowsFor, holdsSplitPieces, progressView, summaryText, typeLabel, typeTitle } from './find_by_player_logic.js';

describe('playerQuery', () => {
  it('turns a SteamID in any form into its SteamID64', () => {
    const id64 = { kind: 'steamId', value: '76561197972576011' };
    expect(playerQuery(' STEAM_0:1:6155141 ')).toEqual(id64);
    expect(playerQuery('[U:1:12310283]')).toEqual(id64);
    expect(playerQuery('76561197972576011')).toEqual(id64);
  });

  it('treats anything else as part of a name, and nothing as no query', () => {
    expect(playerQuery('m00cat')).toEqual({ kind: 'name', value: 'm00cat' });
    expect(playerQuery('   ')).toBeNull();
    expect(playerQuery(undefined)).toBeNull();
  });
});

describe('defaultFolders', () => {
  it("lists the folders of the project's demos once, then the pinned ones", () => {
    const demos = [
      { path: 'D:\\demos\\b\\x.dem' },
      { path: 'D:\\demos\\a\\y.dem' },
      { path: 'd:/DEMOS/a/z.dem' },
    ];
    expect(defaultFolders(demos, ['E:\\library'])).toEqual(['D:\\demos\\a', 'D:\\demos\\b', 'E:\\library']);
  });

  it('leaves out a folder inside another, since subfolders are searched', () => {
    expect(defaultFolders([{ path: 'C:\\dod\\sub\\a.dem' }], ['C:\\dod'])).toEqual(['C:\\dod']);
    expect(withoutNested(['C:\\dod2', 'C:\\dod'])).toEqual(['C:\\dod2', 'C:\\dod']);
  });

  it('is empty for an empty project with no pins', () => {
    expect(defaultFolders([], [])).toEqual([]);
  });
});

describe('rowsFor', () => {
  const match = { path: 'E:\\new\\mine.dem', copies: ['F:\\copy\\mine.dem'], key: '100-abc' };

  it('marks a demo the project holds under another file name as in the project, by its key', () => {
    const [row] = rowsFor([match], [{ path: 'D:\\project\\renamed.dem', file_key: '100-abc' }]);
    expect(row.inProject).toBe(true);
  });

  it('marks one the project holds at a copy\'s path, even without a key', () => {
    const [row] = rowsFor([match], [{ path: 'f:/COPY/mine.dem' }]);
    expect(row.inProject).toBe(true);
  });

  it('leaves a demo the project lacks unmarked', () => {
    const [row] = rowsFor([match], [{ path: 'D:\\other.dem', file_key: '200-def' }]);
    expect(row.inProject).toBe(false);
  });
});

describe('progressView', () => {
  it('runs the bar without a total while listing', () => {
    const view = progressView({ step: 'listing', demosFound: 12 });
    expect(view.indeterminate).toBe(true);
    expect(view.text).toBe('Looking for demos… 12 demos found');
  });

  it('counts demos while checking them', () => {
    expect(progressView({ step: 'keying', done: 5, total: 20 })).toEqual({
      pct: 25, indeterminate: false, text: 'Checking demos 5 / 20',
    });
  });

  it('fills the bar by bytes while reading', () => {
    const MB = 1024 * 1024;
    const view = progressView({ step: 'reading', done: 1, total: 4, bytesDone: 50 * MB, bytesTotal: 200 * MB });
    expect(view.pct).toBe(25);
    expect(view.text).toBe('Reading demos 1 / 4 (50 of 200 MB)');
  });
});

describe('summaryText', () => {
  it('says what was found, what the project lacks and what was skipped', () => {
    const outcome = { demosFound: 30, copiesSkipped: 4, fromCache: 20, readNow: 6, inCloud: 2, unreadable: 1 };
    const rows = [{ inProject: true }, { inProject: false }, { inProject: false }];
    expect(summaryText(outcome, rows, '1.2 s')).toBe(
      'Done in 1.2 s: 3 demos found, 2 not in this project · 30 demos searched · 4 copies of the same demo skipped · 20 known, 6 read now · 2 demo files left in the cloud · 1 unreadable.',
    );
  });

  it('says a cancelled search was cancelled and leaves out what is zero', () => {
    const text = summaryText({ cancelled: true, demosFound: 1, fromCache: 0, readNow: 1 }, [], '0.3 s');
    expect(text).toBe('Cancelled in 0.3 s: 0 demos found, 0 not in this project · 1 demo searched · 0 known, 1 read now.');
  });

  it('names a folder that was not there (an unplugged drive)', () => {
    const outcome = { demosFound: 0, fromCache: 0, readNow: 0, foldersNotFound: ['H:\\demos', 'E:\\old'] };
    expect(summaryText(outcome, [], '0.1 s')).toBe(
      'Done in 0.1 s: 0 demos found, 0 not in this project · 0 demos searched · 0 known, 0 read now · not found or could not be opened, so not searched: H:\\demos, E:\\old.',
    );
  });
});

describe('typeLabel and typeTitle', () => {
  it('says POV for their own recording, Other POV for someone else, HLTV for a proxy', () => {
    expect(typeLabel({ kind: 'recorded', demoType: 'POV' })).toBe('POV');
    expect(typeLabel({ kind: 'inPov', demoType: 'POV' })).toBe('Other POV');
    expect(typeLabel({ kind: 'inHltv', demoType: 'HLTV' })).toBe('HLTV');
  });

  it('names the recorder in a tooltip on Other POV only', () => {
    expect(typeTitle({ kind: 'inPov', recorderName: 'Gorilla' })).toBe('Recorded by Gorilla');
    expect(typeTitle({ kind: 'inPov', recorderName: null })).toBe('');
    expect(typeTitle({ kind: 'recorded', recorderName: 'm00cat' })).toBe('');
    expect(typeTitle({ kind: 'inHltv', recorderName: null, hltvName: 'Philly HLTV' })).toBe('');
  });
});

describe('split pieces in the project (#2076)', () => {
  const uncut = { path: 'E:\\demos\\match.dem', copies: [], key: '900-zzz', map: 'dod_charlie' };
  const piece = (name, map) => ({ path: `D:\\project\\${name}.dem`, signon_maps: [map], file_key: `1-${name}` });
  it('counts a demo as in project when its Split Maps pieces are in', () => {
    const [row] = rowsFor([uncut], [piece('match_split1_charlie', 'dod_charlie'), piece('match_split2_flash', 'dod_flash')]);
    expect(row.inProject).toBe(true);
    expect(row.splitPieces).toBe(true);
  });
  it('knows the older piece names too', () => {
    expect(holdsSplitPieces(['E:\\a\\match.dem'], [piece('match_dod_flash', 'dod_flash')])).toBe(true);
    expect(holdsSplitPieces(['E:\\a\\match.dem'], [piece('match_dod_flash_2', 'dod_flash')])).toBe(true);
  });
  it('is not fooled by another demo, or a multi-map demo', () => {
    expect(rowsFor([uncut], [piece('other_split1_charlie', 'dod_charlie')])[0].inProject).toBe(false);
    expect(rowsFor([uncut], [{ path: 'D:\\p\\match_split1_x.dem', signon_maps: ['a', 'b'] }])[0].inProject).toBe(false);
    expect(rowsFor([uncut], [piece('match2_split1_charlie', 'dod_charlie')])[0].splitPieces).toBe(false);
  });
  it('a demo held itself is not marked as pieces', () => {
    const [row] = rowsFor([uncut], [{ path: 'E:\\demos\\match.dem', file_key: '900-zzz', signon_maps: ['a', 'b'] }]);
    expect(row.inProject).toBe(true);
    expect(row.splitPieces).toBe(false);
  });
});
