import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ locateMissingDemos: vi.fn(), matchDemoFiles: vi.fn(), changedDemos: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./take_index.js', () => ({ renameDemoInTakeIndex: vi.fn() }));

const { createProjectDemos } = await import('./project_demos.js');
const { locateMissingDemos, matchDemoFiles } = await import('./ipc_bridge.js');
const { themedConfirm } = await import('./themed_confirm.js');
const { showToast } = await import('./toast.js');
const { pickPath } = await import('./pick_path.js');
const { renameDemoInTakeIndex } = await import('./take_index.js');

const settle = async () => { for (let i = 0; i < 10; i += 1) await Promise.resolve(); };

function setUp(demos, more = {}) {
  return createProjectDemos({
    getDemos: () => demos,
    getTakeIndex: () => ({}),
    getScanPaths: () => [],
    refreshQueue: vi.fn(),
    scan: vi.fn(),
    removeDemo: vi.fn(),
    ...more,
  });
}

beforeEach(() => vi.clearAllMocks());

describe('markDemosGone while checkMissingDemos runs', () => {
  // A look on focus while a project's own missing-demo check waits on its
  // "use the copies found?" dialog: the check marks its rows itself, so the
  // look must not mark them first and toast a second time (#1376).
  it('leaves the rows to the check that is already looking at them', async () => {
    const a = { name: 'a.dem', path: 'C:/demos/a.dem', file_key: 'k' };
    const app = setUp([a]);
    locateMissingDemos.mockResolvedValue([{ path: a.path, candidate: 'C:/demos/a2.dem' }]);
    let answer;
    themedConfirm.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    const check = app.checkMissingDemos('C:/demos/p.dodstudio', []);
    await settle();
    expect(themedConfirm).toHaveBeenCalledTimes(1);

    expect(await app.markDemosGone([a])).toEqual([]);
    expect(a.missing).toBeUndefined();

    answer(false);
    expect(await check).toBe(1);
    expect(a.missing).toBe(true);
    expect(a.foundAt).toBe('C:/demos/a2.dem');
  });

  it('marks them once the check is over', async () => {
    const a = { name: 'a.dem', path: 'C:/demos/a.dem', file_key: 'k' };
    const app = setUp([a]);
    locateMissingDemos.mockResolvedValueOnce([]);
    expect(await app.checkMissingDemos(null, [])).toBe(0);
    locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: null }]);
    expect(await app.markDemosGone([a])).toEqual([a]);
    expect(a.missing).toBe(true);
  });
});

const row = (name, more = {}) => ({
  name, path: `C:/old/${name}`, file_key: `k-${name}`, streaks: [], ...more,
});
const missingRow = (name, foundAt = null) => row(name, { missing: true, foundAt });

describe('a found copy is used', () => {
  it('only when the file is still the demo that was scanned', async () => {
    const [a, b, c] = [missingRow('a.dem', 'E:/a.dem'), missingRow('b.dem', 'E:/b.dem'), missingRow('c.dem', 'E:/c.dem')];
    const refreshQueue = vi.fn();
    const app = setUp([a, b, c], { refreshQueue });
    matchDemoFiles.mockResolvedValueOnce(['same', 'different', 'unreadable']);
    const done = await app.relocateFound([a, b, c]);
    expect(matchDemoFiles).toHaveBeenCalledWith([
      { path: 'E:/a.dem', file_key: 'k-a.dem' }, { path: 'E:/b.dem', file_key: 'k-b.dem' }, { path: 'E:/c.dem', file_key: 'k-c.dem' },
    ]);
    expect(done).toEqual({ used: [a], gone: ['b.dem', 'c.dem'] });
    expect([a.path, b.path, c.path]).toEqual(['E:/a.dem', 'C:/old/b.dem', 'C:/old/c.dem']);
    expect([a.missing, b.missing, c.missing]).toEqual([false, true, true]);
    expect(refreshQueue).toHaveBeenCalledWith(true);
  });

  it('by one row only: the second of two rows offered the same file stays missing', async () => {
    const [a, b] = [missingRow('a.dem', 'E:/x.dem'), missingRow('b.dem', 'e:/X.dem')];
    const app = setUp([a, b]);
    matchDemoFiles.mockResolvedValueOnce(['same', 'same']);
    expect((await app.relocateFound([a, b])).used).toEqual([a]);
    expect(b.path).toBe('C:/old/b.dem');
    expect(b.missing).toBe(true);
  });

  it('not for a row that left the queue or was pointed elsewhere during the check', async () => {
    const [a, b] = [missingRow('a.dem', 'E:/a.dem'), missingRow('b.dem', 'E:/b.dem')];
    const demos = [a, b];
    const app = setUp(demos);
    let answer;
    matchDemoFiles.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    const done = app.relocateFound([a, b]);
    demos.splice(0, 1);
    b.path = 'F:/b.dem';
    answer(['same', 'same']);
    expect(await done).toEqual({ used: [], gone: [] });
    expect([a.path, b.path]).toEqual(['C:/old/a.dem', 'F:/b.dem']);
  });

  it('keeps the marks, notes, ranges, status and tick of the row', async () => {
    const streak = {
      source_demo: 'C:/old/a.dem', uid: 'old', selected: true, curation: 'Keep', status: 'Captured', notes: 'nice', range: [1, 9],
    };
    const a = { ...missingRow('a.dem', 'E:/new/a.dem'), streaks: [streak] };
    const renameDemoPath = vi.fn();
    const app = setUp([a], { renameDemoPath });
    matchDemoFiles.mockResolvedValueOnce(['same']);
    await app.relocateFound([a]);
    expect(a.streaks).toEqual([{ ...streak, source_demo: 'E:/new/a.dem', uid: undefined }]);
    expect(streak).toMatchObject({ selected: true, curation: 'Keep', status: 'Captured', notes: 'nice', range: [1, 9] });
    expect(renameDemoPath).toHaveBeenCalledWith('C:/old/a.dem', 'E:/new/a.dem');
    expect(renameDemoInTakeIndex).toHaveBeenCalledWith({}, 'C:/old/a.dem', 'E:/new/a.dem');
  });

  it('nothing changes when the files could not be checked', async () => {
    const a = missingRow('a.dem', 'E:/a.dem');
    matchDemoFiles.mockResolvedValueOnce(null);
    expect(await setUp([a]).relocateFound([a])).toBeNull();
    expect(a).toMatchObject({ path: 'C:/old/a.dem', missing: true, foundAt: 'E:/a.dem' });
  });
});

describe('lookForMoved', () => {
  it('tells the search every file the queue uses, and puts what it found on the rows', async () => {
    const [a, b, c] = [missingRow('a.dem'), missingRow('b.dem'), row('c.dem')];
    const app = setUp([a, b, c]);
    locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: 'E:/a.dem' }]);
    const answer = await app.lookForMoved([a, b], { projectPath: 'P:/x.dodstudio', folders: ['Q:/more'] });
    const [, dirs, options] = locateMissingDemos.mock.calls[0];
    expect(dirs).toEqual(['C:/old', 'P:', 'Q:/more']);
    expect(options.taken).toEqual([a.path, b.path, c.path]);
    expect(answer).toEqual({ found: [a], unfound: [], back: [b] });
    expect(a.foundAt).toBe('E:/a.dem');
    expect(b.missing).toBe(false);
  });

  it('near a located demo, looks in its folder only and keeps what an earlier search found', async () => {
    const [a, b] = [missingRow('a.dem', 'F:/earlier/a.dem'), missingRow('b.dem')];
    const near = { from: 'C:/old/z.dem', to: 'E:/new/z.dem' };
    locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: null }, { path: b.path, candidate: 'E:/new/b.dem' }]);
    await setUp([a, b]).lookForMoved([a, b], { near });
    const [, dirs, options] = locateMissingDemos.mock.calls[0];
    expect(dirs).toEqual(['E:/new']);
    expect(options.moved).toEqual(near);
    expect(a.foundAt).toBe('F:/earlier/a.dem');
    expect(b.foundAt).toBe('E:/new/b.dem');
  });

  it('another project opened meanwhile: the rows of neither are touched', async () => {
    const [a, b, c] = ['a.dem', 'b.dem', 'c.dem'].map((n) => missingRow(n));
    const demos = [a, b, c];
    const app = setUp(demos);
    let answer;
    locateMissingDemos.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    const look = app.lookForMoved([a, b, c]);
    const other = missingRow('a.dem'); // the same path, in the project opened now
    demos.splice(0, 3, other);
    answer([{ path: a.path, candidate: 'E:/a.dem' }, { path: b.path, candidate: null }]); // c is back
    expect(await look).toEqual({ found: [], unfound: [], back: [] });
    expect(a.foundAt).toBeNull();
    expect(c.missing).toBe(true);
    expect(other.foundAt).toBeNull();
  });

  it('a search that failed clears no missing state', async () => {
    const a = missingRow('a.dem');
    locateMissingDemos.mockResolvedValueOnce(null);
    expect(await setUp([a]).lookForMoved([a])).toBeNull();
    expect(a.missing).toBe(true);
  });
});

describe('Locate…', () => {
  it('a file that matches is used, then the others are looked for near it', async () => {
    const a = missingRow('a.dem');
    const offerOthers = vi.fn(async () => {});
    const app = setUp([a], { offerOthers });
    pickPath.mockResolvedValueOnce('E:/new/a.dem');
    matchDemoFiles.mockResolvedValueOnce(['same']);
    await app.locateDemoByHand(a);
    expect(a).toMatchObject({ path: 'E:/new/a.dem', missing: false });
    expect(offerOthers).toHaveBeenCalledWith({ from: 'C:/old/a.dem', to: 'E:/new/a.dem' });
  });

  it.each([['different'], ['unreadable']])('a %s file changes nothing and looks for no others', async (match) => {
    const a = missingRow('a.dem');
    const offerOthers = vi.fn();
    const app = setUp([a], { offerOthers });
    pickPath.mockResolvedValueOnce('E:/new/other.dem');
    matchDemoFiles.mockResolvedValueOnce([match]);
    themedConfirm.mockResolvedValueOnce(false);
    await app.locateDemoByHand(a);
    expect(a).toMatchObject({ path: 'C:/old/a.dem', missing: true });
    expect(themedConfirm).toHaveBeenCalledTimes(match === 'different' ? 1 : 0);
    expect(offerOthers).not.toHaveBeenCalled();
  });

  it("refuses another row's own file", async () => {
    const [a, b] = [missingRow('a.dem'), row('b.dem')];
    const app = setUp([a, b]);
    pickPath.mockResolvedValueOnce('c:/OLD/b.dem');
    await app.locateDemoByHand(a);
    expect(a.path).toBe('C:/old/a.dem');
    expect(matchDemoFiles).not.toHaveBeenCalled();
    expect(showToast.mock.calls[0][1]).toBe('error');
  });

  it('a demo with no saved key is taken on the word of the user, and says nothing about the others', async () => {
    const a = { ...missingRow('a.dem'), file_key: '' };
    const offerOthers = vi.fn();
    pickPath.mockResolvedValueOnce('E:/new/a.dem');
    await setUp([a], { offerOthers }).locateDemoByHand(a);
    expect(a.path).toBe('E:/new/a.dem');
    expect(offerOthers).not.toHaveBeenCalled();
  });
});
