import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { TEST_DEMO_FOLDER, playerQuery, defaultFolders, withoutNested, rowsFor, tickedAtStart, inProjectCell, progressView, summaryText, typeLabel, typeTitle, sameMatchCell, sameMatchCount } from './find_by_player_logic.js';
import { STRINGS } from './strings.js';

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
    // A test folder, which the search of the folder around it leaves out (#2135).
    expect(withoutNested(['C:\\dod', 'c:/DOD/DsTest', 'C:\\dod\\dstest\\old', 'C:\\dod\\lan'])).toEqual(['C:\\dod', 'c:/DOD/DsTest']);
    const rust = readFileSync(new URL('../../hl-demo-auditor/src/test_demos.rs', import.meta.url), 'utf8');
    expect(rust).toContain(`TEST_DEMO_FOLDER: &str = "${TEST_DEMO_FOLDER}"`);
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

  it('leaves the whole demo not in project when the project holds only a damaged copy of it', () => {
    const inProject = (end, file_tail) => rowsFor([{ ...match, end }], [{ path: 'D:\\p\\x.dem', file_key: '100-abc', file_tail }])[0].inProject;
    expect(inProject('whole', 'damaged')).toBe(false);
    expect(inProject('whole', 'whole')).toBe(true);
    // An end nobody read says nothing: the key decides.
    expect([inProject(null, 'whole'), inProject('whole', undefined)]).toEqual([true, true]);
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

describe('other lengths of one recording (#2075)', () => {
  const whole = {
    path: 'E:\\hltv\\armory_whole.dem',
    copies: [],
    key: '900-aaa',
    lengthSecs: 2629.1,
    otherLengths: [
      { path: 'E:\\hltv\\armory_trim.dem', copies: ['F:\\x\\armory_trim.dem'], key: '300-aaa', lengthSecs: 1340 },
      { path: 'E:\\hltv\\armory_5s.dem', copies: [], key: '2-aaa', lengthSecs: 5 },
    ],
  };

  it('marks a row the project holds only at another length, by key or by any of its copies\' paths, and leaves it unticked', () => {
    for (const demos of [[{ path: 'D:\\p\\renamed.dem', file_key: '2-aaa' }], [{ path: 'f:/X/armory_trim.dem' }]]) {
      const rows = rowsFor([whole], demos);
      expect(rows[0].inProject).toBe(false);
      expect(rows[0].otherLengthHeld).toBe(true);
      expect(tickedAtStart(rows).size).toBe(0);
      expect(inProjectCell(rows[0]).text).toBe('Other length in project');
    }
  });

  it('starts ticked when the project holds no length of it', () => {
    const rows = rowsFor([whole], [{ path: 'D:\\other.dem', file_key: '1-zzz' }]);
    expect(rows[0].otherLengthHeld).toBe(false);
    expect([...tickedAtStart(rows)]).toEqual([whole.path]);
    expect(inProjectCell(rows[0]).text).toBe('');
  });

  it('says in project when the project holds the length shown, whatever it holds besides', () => {
    const rows = rowsFor([whole], [{ path: 'x', file_key: '900-aaa' }, { path: 'y', file_key: '2-aaa' }]);
    expect(rows[0].inProject).toBe(true);
    expect(rows[0].otherLengthHeld).toBe(false);
    expect(inProjectCell(rows[0]).text).toBe('Yes');
  });

  it('counts the other lengths in the summary line', () => {
    const rows = rowsFor([whole], []);
    expect(summaryText({ demosFound: 3 }, rows, '1 s')).toContain('2 other lengths of a listed recording shown in its row');
    expect(summaryText({ demosFound: 1 }, rowsFor([{ ...whole, otherLengths: [] }], []), '1 s')).not.toContain('other length');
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
  it('counts the test-made demos it left out (#2135)', () => {
    expect(summaryText({ demosFound: 3, testDemos: 2 }, [], '1 s')).toContain('2 test demos left out');
    expect(summaryText({ demosFound: 3 }, [], '1 s')).not.toContain('left out');
  });

  it('says what was found, what the project lacks and what was skipped', () => {
    const outcome = { demosFound: 30, copiesSkipped: 4, fromCache: 20, readNow: 6, inCloud: 2, unreadable: 1 };
    const rows = [{ inProject: true }, { inProject: false }, { inProject: false }];
    expect(summaryText(outcome, rows, '1.2 s')).toBe(
      'Done in 1.2 s: 3 demos found, 2 not in this project · 30 demos searched · 4 copies of the same demo skipped · 20 known, 6 read now · 2 demo files left in the cloud · 1 unreadable.',
    );
  });

  it('counts the old cached demos whose start was read for the new grouping (#2075)', () => {
    const outcome = { demosFound: 2, fromCache: 2, readNow: 0, startsRead: 2 };
    expect(summaryText(outcome, [], '0.4 s')).toBe(
      'Done in 0.4 s: 0 demos found, 0 not in this project · 2 demos searched · 2 known, 0 read now · 2 starts read for the new grouping.',
    );
    expect(summaryText({ ...outcome, startsRead: 1 }, [], '0.4 s')).toContain('· 1 start read for the new grouping.');
    expect(summaryText({ ...outcome, startsRead: 1, startsUnread: 1 }, [], '0.4 s')).toContain('· 1 start read for the new grouping · 1 start could not be read, tried again next search.');
    expect(summaryText({ ...outcome, startsUnread: 2 }, [], '0.4 s')).toContain('2 starts could not be read');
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
  const uncut = { path: 'E:\\demos\\match.dem', copies: [], key: '900-zzz', map: 'dod_charlie', maps: ['dod_charlie', 'dod_flash'], demoType: 'POV', recorderName: 'm00cat' };
  const piece = (name, map, extra = {}) => ({ path: `D:\\project\\${name}.dem`, signon_maps: [map], file_key: `1-${name}`, is_pov: true, recorder_name: 'm00cat', ...extra });
  const both = [piece('match_split1_charlie', 'dod_charlie'), piece('match_split2_flash', 'dod_flash')];
  it('counts a demo as in project when the piece of every map is in', () => {
    const [row] = rowsFor([uncut], both);
    expect(row.inProject).toBe(true);
    expect(row.splitPieces).toEqual({ have: 2, of: 2 });
    expect(inProjectCell(row).text).toBe('Split pieces in project');
  });
  it('a demo with only some of its pieces in stays tickable, unticked, and says how many (owner, 2026-12-17)', () => {
    const [row] = rowsFor([uncut], [both[1]]);
    expect(row.inProject).toBe(false);
    expect(row.splitPieces).toEqual({ have: 1, of: 2 });
    expect(inProjectCell(row).text).toBe('Split pieces in project (1 of 2 maps)');
    expect(tickedAtStart([row]).size).toBe(0);
  });
  it('names the pieces, not the other length, when the first piece is also an other length of the demo (#2075)', () => {
    // A Split Maps first piece is a cut of its source, so the search folds it in as an other length.
    const folded = { ...uncut, otherLengths: [{ path: 'E:\\pieces\\match_split1_charlie.dem', copies: [], key: '1-match_split1_charlie', lengthSecs: 900 }] };
    const [some] = rowsFor([folded], [both[0]]);
    expect(some.inProject).toBe(false);
    expect(some.otherLengthHeld).toBe(true);
    expect(inProjectCell(some).text).toBe('Split pieces in project (1 of 2 maps)');
    expect(tickedAtStart([some]).size).toBe(0);
    const [all] = rowsFor([folded], both);
    expect(all.inProject).toBe(true);
    expect(all.otherLengthHeld).toBe(false);
    expect(inProjectCell(all).text).toBe('Split pieces in project');
  });
  it('a demo with no piece in starts ticked', () => {
    const rows = rowsFor([uncut], []);
    expect(rows[0].splitPieces).toBe(null);
    expect(tickedAtStart(rows).has(uncut.path)).toBe(true);
  });
  it('knows the older piece names, and a repaired copy\'s pieces', () => {
    const oldNames = [piece('match_dod_charlie', 'dod_charlie'), piece('match_dod_flash', 'dod_flash')];
    expect(rowsFor([uncut], oldNames)[0].splitPieces).toEqual({ have: 2, of: 2 });
    const repaired = [piece('match_repaired_split1_charlie', 'dod_charlie'), piece('match_repaired_split2_flash', 'dod_flash')];
    expect(rowsFor([uncut], repaired)[0].inProject).toBe(true);
  });
  it('a piece from a project saved before the map list needs its name and map_name only', () => {
    const old = both.map(({ signon_maps, ...rest }, i) => ({ ...rest, map_name: ['dod_charlie', 'dod_flash'][i] }));
    expect(rowsFor([uncut], old)[0].inProject).toBe(true);
  });
  it('is not fooled by another demo of the same name (other recorder, other kind, other map)', () => {
    expect(rowsFor([uncut], [piece('match_split1_charlie', 'dod_charlie', { recorder_name: 'bob' })])[0].splitPieces).toBe(null);
    expect(rowsFor([{ ...uncut, demoType: 'HLTV', recorderName: null }], [both[0]])[0].splitPieces).toBe(null);
    expect(rowsFor([uncut], [piece('match_split1_notes', 'dod_charlie')])[0].splitPieces).toBe(null);
    expect(rowsFor([uncut], [piece('match_split1_charlie', 'dod_flash')])[0].splitPieces).toBe(null);
    expect(rowsFor([uncut], [piece('match2_split1_charlie', 'dod_charlie')])[0].splitPieces).toBe(null);
  });
  it('a one-map demo is never the source of pieces', () => {
    const one = { ...uncut, maps: ['dod_flash'] };
    expect(rowsFor([one], [piece('match_dod_flash', 'dod_flash')])[0].splitPieces).toBe(null);
    expect(rowsFor([{ ...uncut, maps: undefined }], both)[0].splitPieces).toBe(null);
  });
  it('an empty map name matches nothing', () => {
    expect(rowsFor([{ ...uncut, maps: ['', ''] }], [piece('match_split1_', '')])[0].splitPieces).toBe(null);
  });
  it('a multi-map demo in the queue is not a piece', () => {
    expect(rowsFor([uncut], [{ ...both[0], signon_maps: ['dod_charlie', 'dod_flash'] }])[0].splitPieces).toBe(null);
  });
  it('a demo held itself is not marked as pieces', () => {
    const [row] = rowsFor([uncut], [{ path: 'E:\\demos\\match.dem', file_key: '900-zzz', signon_maps: ['a', 'b'] }]);
    expect(row.inProject).toBe(true);
    expect(row.splitPieces).toBe(null);
    expect(inProjectCell(row).text).toBe('Yes');
  });
  it('reads the queue the same number of times for 10 matches as for 1000', () => {
    const queue = Array.from({ length: 200 }, (_, i) => piece(`other${i}`, 'dod_flash'));
    const reads = (count) => {
      const matches = Array.from({ length: count }, (_, i) => ({ ...uncut, path: `E:\\x\\m${i}.dem`, key: `k${i}` }));
      let n = 0;
      const demos = new Proxy(queue, { get(target, key) { if (key === Symbol.iterator || /^\d+$/.test(String(key))) n += 1; return Reflect.get(target, key); } });
      rowsFor(matches, demos);
      return n;
    };
    expect(reads(1000)).toBe(reads(10));
  });
  it('pieces named after two copies count together', () => {
    const listed = { ...uncut, path: 'E:\\a\\match.dem', copies: ['E:\\b\\other.dem'] };
    const [row] = rowsFor([listed], [piece('match_split1_charlie', 'dod_charlie'), piece('other_split2_flash', 'dod_flash')]);
    expect(row.inProject).toBe(true);
    expect(row.splitPieces).toEqual({ have: 2, of: 2 });
  });
  it('finds the pieces under a copy\'s file name (a row is listed under one copy)', () => {
    const listed = { ...uncut, path: 'E:\\backup\\match (copy).dem', copies: ['E:\\demos\\match.dem'] };
    const [row] = rowsFor([listed], both);
    expect(row.inProject).toBe(true);
    expect(row.splitPieces).toEqual({ have: 2, of: 2 });
  });
  it('a recorder who renamed between maps still matches, by id or by any name they had', () => {
    const renamed = [piece('match_split1_charlie', 'dod_charlie', { recorder_name: 'old name', recorder_id: '76561197972576010' }), piece('match_split2_flash', 'dod_flash', { recorder_name: 'new name', recorder_id: '76561197972576010' })];
    const byId = { ...uncut, recorderName: 'new name', recorderId: '76561197972576010', recorderNames: ['old name', 'new name'] };
    expect(rowsFor([byId], renamed)[0].inProject).toBe(true);
    const byNames = { ...uncut, recorderName: 'new name', recorderNames: ['old name', 'new name'] };
    expect(rowsFor([byNames], renamed)[0].inProject).toBe(true);
    // Another recorder's id is another demo.
    expect(rowsFor([{ ...byId, recorderId: '76561197960287930' }], renamed)[0].splitPieces).toBe(null);
  });
  it('a damaged or missing piece does not make the demo held', () => {
    const damaged = [both[0], { ...both[1], damage: { bytes_unread: 10 } }];
    const [row] = rowsFor([uncut], damaged);
    expect(row.inProject).toBe(false);
    expect(row.splitPieces).toEqual({ have: 1, of: 2 });
    expect(rowsFor([uncut], [both[0], { ...both[1], missing: true }])[0].inProject).toBe(false);
  });
  it('a piece written beside an older one, " (2)", counts', () => {
    const second = [piece('match_split1_charlie (2)', 'dod_charlie'), piece('match_split2_flash (3)', 'dod_flash')];
    expect(rowsFor([uncut], second)[0].inProject).toBe(true);
  });
});

describe('rows of one match (#2119)', () => {
  const rows = [
    { path: 'a.dem', sameMatch: 1 },
    { path: 'b.dem', sameMatch: 1 },
    { path: 'c.dem', sameMatch: null },
    { path: 'd.dem', sameMatch: 2 },
    { path: 'e.dem', sameMatch: 2 },
    { path: 'f.dem', sameMatch: 3 },
    { path: 'g.dem', sameMatch: 3 },
  ];

  it('labels each row with its match and gives neighbouring matches different bands', () => {
    const cells = rows.map(sameMatchCell);
    expect(cells.map((c) => c.text)).toEqual(['Match 1', 'Match 1', '', 'Match 2', 'Match 2', 'Match 3', 'Match 3']);
    expect(cells[0].band).toBe(cells[1].band);
    expect(cells[3].band).not.toBe(cells[1].band);
    expect(cells[5].band).not.toBe(cells[3].band);
    expect(cells[2]).toEqual({ text: '', title: '', band: '', bandTitle: '' });
    expect(cells[0].bandTitle).toContain('Light blue and grey only alternate');
    expect(cells[0].title).toContain('same map, server and players');
    // A quick test before any scan; the queue's grouping is the full one.
    expect(cells[0].title).toContain("the queue's Group by: Match, after a scan, is the full one");
  });

  it('says in the legend what a band means and the one rematch it cannot tell', () => {
    const legend = STRINGS.FIND_BY_PLAYER.MATCH_LEGEND;
    expect(legend).toContain('Rows with the same Match number are recordings of one match');
    expect(legend).toContain('The coloured bar on the left of those rows only tells two matches next to each other apart: light blue and grey take turns. The colour means nothing else.');
    expect(legend).toContain('A rematch gets its own number unless it was played straight after on the same server.');
  });

  it('counts the matches in the summary line, and says nothing when there are none', () => {
    expect(sameMatchCount(rows)).toBe(3);
    expect(summaryText({ demosFound: 7 }, rowsFor(rows, []), '1 s')).toContain('3 matches with more than one recording listed together');
    expect(summaryText({ demosFound: 1 }, rowsFor([{ path: 'x.dem' }], []), '1 s')).not.toContain('listed together');
  });
});
