import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ checkDemoMaps: vi.fn(), downloadMap: vi.fn() }));
vi.mock('./download_progress.js', () => ({ mapDownloadLine: vi.fn(), showBytes: vi.fn(), showSliding: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { listen } from '@tauri-apps/api/event';
import { checkDemoMaps } from './ipc_bridge.js';
import { refreshMapWarnings, resetMapWarnings, keepMapWarningsFor, renameMapWarningPath, listMapProblems, listLibraryUses, dropArrivedWads, usesBannerStatus, initMapWarnings, visibleMapProblems } from './map_warnings.js';

const OLD = 0xbb690c32;
const NEW = 0xe4d5f058;
const row = (demoName, state, expectedChecksum) => ({
  demoName, state, expectedChecksum, mapName: 'dod_chemille', detail: '',
});

describe('the map warning banner keeps a wrong build when a good demo of the same map follows (#1539)', () => {
  beforeEach(() => {
    globalThis.document = { querySelector: () => null };
    resetMapWarnings();
  });

  it.each([
    ['wrong build first', [row('old.dem', 'wrongBuild', OLD), row('new.dem', 'ok', NEW)]],
    ['good demo first', [row('new.dem', 'ok', NEW), row('old.dem', 'wrongBuild', OLD)]],
  ])('%s', async (_, rows) => {
    checkDemoMaps.mockResolvedValue(rows);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    const problems = listMapProblems();
    expect(problems).toHaveLength(1);
    expect(problems[0].demos).toEqual(['old.dem']);
  });

  it('drops the warning once that build is the installed one', async () => {
    checkDemoMaps.mockResolvedValue([row('old.dem', 'wrongBuild', OLD)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    checkDemoMaps.mockResolvedValue([row('old.dem', 'ok', OLD)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()).toHaveLength(0);
  });

  it('lists two builds of one map as two problems', async () => {
    checkDemoMaps.mockResolvedValue([row('a.dem', 'wrongBuild', OLD), row('b.dem', 'wrongBuild', NEW)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()).toHaveLength(2);
  });
});

describe('demos that play on a build from the map builds are news, not problems (#1547)', () => {
  beforeEach(() => {
    globalThis.document = { querySelector: () => null };
    resetMapWarnings();
  });

  it('lists them by map and build instead of as a problem', async () => {
    checkDemoMaps.mockResolvedValue([row('old.dem', 'fromLibrary', OLD), row('older.dem', 'fromLibrary', OLD)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()).toHaveLength(0);
    expect(listLibraryUses()).toEqual([
      { key: `dod_chemille:${OLD}`, mapName: 'dod_chemille', checksum: OLD, demos: ['old.dem', 'older.dem'] },
    ]);
  });

  it('clears the different-version problem once the build is in the map builds', async () => {
    checkDemoMaps.mockResolvedValue([row('old.dem', 'wrongBuild', OLD)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()).toHaveLength(1);
    checkDemoMaps.mockResolvedValue([row('old.dem', 'fromLibrary', OLD)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()).toHaveLength(0);
    expect(listLibraryUses()).toHaveLength(1);
  });

  it('keeps the copy found beside the map for the problem row', async () => {
    checkDemoMaps.mockResolvedValue([
      { ...row('old.dem', 'wrongBuild', OLD), copyBeside: 'C:/g/dod/maps/dod_chemille.bsp.bak' },
    ]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()[0].copyBeside).toBe('C:/g/dod/maps/dod_chemille.bsp.bak');
  });

  it('forgets them when the queue is cleared', async () => {
    checkDemoMaps.mockResolvedValue([row('old.dem', 'fromLibrary', OLD)]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    resetMapWarnings();
    expect(listLibraryUses()).toHaveLength(0);
  });
});

describe('a file of the user\'s in dod_addon\maps (#1547)', () => {
  beforeEach(() => {
    globalThis.document = { querySelector: () => null };
    resetMapWarnings();
  });

  it('is kept on the problem row, with the demos to check again', async () => {
    checkDemoMaps.mockResolvedValue([
      { ...row('old.dem', 'wrongBuild', OLD), demoPath: 'C:/d/old.dem', addonFile: 'C:/g/dod_addon/maps/dod_chemille.bsp' },
    ]);
    await refreshMapWarnings(['C:/d/old.dem'], 'C:/g/hl.exe');
    const [problem] = listMapProblems();
    expect(problem.addonFile).toBe('C:/g/dod_addon/maps/dod_chemille.bsp');
    expect(problem.demoPaths).toEqual(['C:/d/old.dem']);
  });
});

describe('a map missing a WAD file is listed beside the map itself (#1592)', () => {
  beforeEach(() => {
    globalThis.document = { querySelector: () => null };
    resetMapWarnings();
  });

  const withWads = (demoName, state, missingWads) => ({ ...row(demoName, state, NEW), demoPath: `C:/d/${demoName}`, missingWads });

  it('lists the WADs of a map that is otherwise fine, once for all its demos', async () => {
    checkDemoMaps.mockResolvedValue([withWads('a.dem', 'ok', ['anjou2.wad']), withWads('b.dem', 'ok', ['anjou2.wad'])]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    const problems = listMapProblems();
    expect(problems).toHaveLength(1);
    expect(problems[0]).toMatchObject({ state: 'missingWads', wads: ['anjou2.wad'], demos: ['a.dem', 'b.dem'] });
  });

  it('keeps it beside a different-version problem of the same map', async () => {
    checkDemoMaps.mockResolvedValue([withWads('a.dem', 'wrongBuild', ['anjou2.wad'])]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems().map((p) => p.state).sort()).toEqual(['missingWads', 'wrongBuild']);
  });

  it('clears it once the map check finds the WADs', async () => {
    checkDemoMaps.mockResolvedValue([withWads('a.dem', 'ok', ['anjou2.wad'])]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    checkDemoMaps.mockResolvedValue([withWads('a.dem', 'ok', [])]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(listMapProblems()).toHaveLength(0);
  });

  it('drops WADs got elsewhere (the ask, a toast), keeping the ones still missing (#1594 review)', async () => {
    checkDemoMaps.mockResolvedValue([withWads('a.dem', 'ok', ['anjou2.wad', 'italy.wad'])]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    expect(dropArrivedWads(['Anjou2.WAD'])).toBe(true);
    expect(listMapProblems()[0].wads).toEqual(['italy.wad']);
    expect(dropArrivedWads(['other.wad'])).toBe(false);
    expect(dropArrivedWads(['italy.wad'])).toBe(true);
    expect(listMapProblems()).toHaveLength(0);
  });
});

describe('the banner shows its own bar for maps only (#1617)', () => {
  it('a WAD row downloads under the bottom-left panel, a map row under the banner line', () => {
    expect(usesBannerStatus({ state: 'missingWads' })).toBe(false);
    expect(usesBannerStatus({ state: 'wrongBuild' })).toBe(true);
  });
});

describe('the banner follows the queue when it is replaced (#2007)', () => {
  // A missing map's row for the demo at `path`, as checkDemoMaps answers.
  const missing = (path, mapName) => ({
    demoPath: path, demoName: path.split('/').pop(), state: 'missing', expectedChecksum: OLD, mapName, detail: '',
  });

  beforeEach(() => {
    globalThis.document = { querySelector: () => null };
    resetMapWarnings();
  });

  it('drops the maps of sessions no longer in the queue', async () => {
    // Rescan Recent Sessions scans A, then B, then reopens C.
    checkDemoMaps.mockResolvedValue([
      missing('D:/a/1.dem', 'dod_saints2_b2'), missing('D:/a/2.dem', 'dod_armory_b6'),
      missing('D:/b/1.dem', 'dod_saints2_b2'), missing('D:/c/1.dem', 'dod_harrington'),
    ]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    keepMapWarningsFor(['D:/c/1.dem', 'D:/c/2.dem']);
    const problems = listMapProblems();
    expect(problems.map((p) => p.mapName)).toEqual(['dod_harrington']);
    expect(problems[0].demoPaths).toEqual(['D:/c/1.dem']);
  });

  it("keeps a map's row with only the demos still queued", async () => {
    checkDemoMaps.mockResolvedValue([missing('D:/a/1.dem', 'dod_saints2_b2'), missing('D:/b/2.dem', 'dod_saints2_b2')]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    keepMapWarningsFor(['D:/b/2.dem']);
    expect(listMapProblems()[0].demos).toEqual(['2.dem']);
    expect(listMapProblems()[0].demoPaths).toEqual(['D:/b/2.dem']);
  });

  it('drops the note of demos playing on a library build once they leave the queue', async () => {
    checkDemoMaps.mockResolvedValue([
      { ...missing('D:/a/old.dem', 'dod_chemille'), state: 'fromLibrary' },
      { ...missing('D:/c/older.dem', 'dod_chemille'), state: 'fromLibrary' },
    ]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    keepMapWarningsFor(['D:/c/older.dem']);
    expect(listLibraryUses()[0].demos).toEqual(['older.dem']);
    keepMapWarningsFor(['D:/c/other.dem']);
    expect(listLibraryUses()).toEqual([]);
  });

  it('a map check that ends after the queue changed adds nothing for the demos that left', async () => {
    let answer;
    checkDemoMaps.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    const late = refreshMapWarnings(['D:/a/1.dem'], 'C:/g/hl.exe');
    // The next project opens while A's check still reads its demos.
    keepMapWarningsFor(['D:/c/1.dem']);
    answer([missing('D:/a/1.dem', 'dod_saints2_b2'), { ...missing('D:/a/1.dem', 'dod_chemille'), state: 'fromLibrary' }]);
    await late;
    expect(listMapProblems()).toEqual([]);
    expect(listLibraryUses()).toEqual([]);
  });

  it('a map check that ends with no change to the queue keeps all it found', async () => {
    let answer;
    checkDemoMaps.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    keepMapWarningsFor(['D:/c/1.dem']);
    const check = refreshMapWarnings(['D:/d/1.dem'], 'C:/g/hl.exe');
    answer([missing('D:/d/1.dem', 'dod_saints2_b2')]);
    await check;
    expect(listMapProblems().map((p) => p.demoPaths)).toEqual([['D:/d/1.dem']]);
  });

  it('a demo found at a new path keeps its map on the banner when the queue next changes', async () => {
    checkDemoMaps.mockResolvedValue([missing('D:/a/1.dem', 'dod_harrington')]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    renameMapWarningPath('D:/a/1.dem', 'E:/moved/1.dem');
    keepMapWarningsFor(['E:/moved/1.dem']);
    expect(listMapProblems()[0].demoPaths).toEqual(['E:/moved/1.dem']);
    expect(listMapProblems()[0].demos).toEqual(['1.dem']);
  });

  it('a row dismissed before its demo moves stays dismissed', async () => {
    checkDemoMaps.mockResolvedValue([missing('D:/a/1.dem', 'dod_harrington')]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    // A row is dismissed only through the banner's click handler.
    listen.mockResolvedValue(() => {});
    globalThis.HTMLElement = class {};
    let click;
    const banner = { addEventListener: (type, fn) => { if (type === 'click') click = fn; } };
    globalThis.document = { querySelector: (selector) => (selector === '#map-warning-banner' ? banner : null) };
    initMapWarnings(() => 'C:/g/hl.exe', { mapBuildActions: {} });
    expect(visibleMapProblems()).toHaveLength(1);
    await click({
      target: Object.assign(new HTMLElement(), {
        id: '',
        classList: { contains: (c) => c === 'map-row-dismiss' },
        dataset: { key: visibleMapProblems()[0].key },
      }),
    });
    renameMapWarningPath('D:/a/1.dem', 'E:/moved/1.dem');
    keepMapWarningsFor(['E:/moved/1.dem']);
    expect(visibleMapProblems()).toEqual([]);
  });

  it('a demo renamed in its move is listed by its new name', async () => {
    checkDemoMaps.mockResolvedValue([missing('D:/a/1.dem', 'dod_harrington'), missing('D:/a/2.dem', 'dod_harrington')]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    renameMapWarningPath('D:/a/1.dem', 'E:/moved/match1.dem');
    expect(listMapProblems()[0].demos).toEqual(['2.dem', 'match1.dem']);
    expect(listMapProblems()[0].demoPaths).toEqual(['E:/moved/match1.dem', 'D:/a/2.dem']);
  });

  it("the note keeps no demo that left because a queued demo in another folder shares its name", async () => {
    checkDemoMaps.mockResolvedValue([{ ...missing('D:/a/x.dem', 'dod_chemille'), state: 'fromLibrary' }]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    keepMapWarningsFor(['D:/c/x.dem']);
    expect(listLibraryUses()).toEqual([]);
  });

  it('the note counts a name once when two queued folders hold it, and keeps it while one stays', async () => {
    checkDemoMaps.mockResolvedValue([
      { ...missing('D:/a/x.dem', 'dod_chemille'), state: 'fromLibrary' },
      { ...missing('D:/c/x.dem', 'dod_chemille'), state: 'fromLibrary' },
    ]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    keepMapWarningsFor(['D:/c/x.dem']);
    expect(listLibraryUses()[0].demos).toEqual(['x.dem']);
    expect(listLibraryUses()[0].demoPaths).toEqual(['D:/c/x.dem']);
  });

  it('leaves every problem whose demos are all still queued', async () => {
    checkDemoMaps.mockResolvedValue([missing('D:/c/1.dem', 'dod_harrington')]);
    await refreshMapWarnings(['x'], 'C:/g/hl.exe');
    keepMapWarningsFor(['D:/c/1.dem', 'D:/c/2.dem']);
    expect(listMapProblems()).toHaveLength(1);
  });
});
