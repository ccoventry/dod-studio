import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ locateMissingDemos: vi.fn(), matchDemoFiles: vi.fn(), changedDemos: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(), isThemedConfirmOpen: vi.fn(() => false) }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./take_index.js', () => ({ renameDemoInTakeIndex: vi.fn() }));

const { createProjectDemos, mergeOffered, mergeKeptGroups } = await import('./project_demos.js');
const { locateMissingDemos, matchDemoFiles, changedDemos } = await import('./ipc_bridge.js');
const { themedConfirm, isThemedConfirmOpen } = await import('./themed_confirm.js');
const { showToast } = await import('./toast.js');
const { pickPath } = await import('./pick_path.js');
const { renameDemoInTakeIndex } = await import('./take_index.js');
const { DEMO_JOB, beginDemoJob, demoJobOf } = await import('./queue_demo_jobs.js');
const { STRINGS } = await import('./strings.js');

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

// Reset, not cleared: an answer one test queued and never used is not the next one's.
beforeEach(() => vi.resetAllMocks());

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
      { path: 'E:/a.dem', file_key: 'k-a.dem', cut_off: false }, { path: 'E:/b.dem', file_key: 'k-b.dem', cut_off: false },
      { path: 'E:/c.dem', file_key: 'k-c.dem', cut_off: false },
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

  it('not for a row whose own file came back during the check', async () => {
    const a = missingRow('a.dem', 'E:/a.dem');
    let answer;
    matchDemoFiles.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    const app = setUp([a]);
    const done = app.relocateFound([a]);
    app.markDemosBack([a]);
    answer(['same']);
    expect(await done).toEqual({ used: [], gone: [] });
    expect(a.path).toBe('C:/old/a.dem');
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
    await setUp([a, b]).lookForMoved([a, b], { moved: near, nearMoved: true });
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

  it('a row pointed elsewhere meanwhile is neither marked, found nor back', async () => {
    const [a, b] = [missingRow('a.dem'), missingRow('b.dem')];
    let answer;
    locateMissingDemos.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    const look = setUp([a, b]).lookForMoved([a, b]);
    a.path = 'F:/a.dem';
    b.path = 'F:/b.dem';
    answer([{ path: 'C:/old/a.dem', candidate: 'E:/a.dem' }]); // b's old file is back
    expect(await look).toEqual({ found: [], unfound: [], back: [] });
    expect(a.foundAt).toBeNull();
    expect(b.missing).toBe(true);
  });

  it('goes by a demo located earlier, and passes on who follows the search', async () => {
    const a = missingRow('a.dem');
    const options = { moved: { from: 'C:/old/z.dem', to: 'E:/new/z.dem' }, onSearch: () => {}, onSamePlace: () => {} };
    locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: null }]);
    await setUp([a]).lookForMoved([a], options);
    expect(locateMissingDemos.mock.calls[0][1]).toEqual(['C:/old']);
    expect(locateMissingDemos.mock.calls[0][2]).toMatchObject(options);
  });

  it('marks a row whose file may be in the cloud, beyond where the search stopped, or damaged', async () => {
    const [a, b, c] = [missingRow('a.dem'), missingRow('b.dem'), missingRow('c.dem')];
    locateMissingDemos.mockResolvedValueOnce([
      { path: a.path, candidate: null, online_only: true }, { path: b.path, candidate: null, search_stopped_early: true },
      { path: c.path, candidate: null, ends_differ: true },
    ]);
    await setUp([a, b, c]).lookForMoved([a, b, c]);
    expect([a.onlineOnly, a.searchStopped]).toEqual([true, false]);
    expect([b.onlineOnly, b.searchStopped]).toEqual([false, true]);
    expect([a, b, c].map((d) => d.damagedFound)).toEqual([false, false, true]);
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
    expect(offerOthers).toHaveBeenCalledWith({ from: 'C:/old/a.dem', to: 'E:/new/a.dem' }, undefined);
  });

  describe('a demo in use', () => {
    it('stays where it is on Use found copy too, and the others move', async () => {
      const [a, b] = [missingRow('a.dem', 'E:/a.dem'), missingRow('b.dem', 'E:/b.dem')];
      matchDemoFiles.mockResolvedValueOnce(['same', 'same']);
      await setUp([a, b], { isInUse: (d) => d === a }).useFoundCopies([a, b]);
      expect([a.path, a.foundAt, b.path]).toEqual(['C:/old/a.dem', 'E:/a.dem', 'E:/b.dem']);
      expect(showToast.mock.calls.map(([text]) => text)).toEqual([STRINGS.MAIN.demosInUse(['a.dem']), STRINGS.MAIN.relocatedDemosToast(1)]);
    });

    it('stays where it is when its identical copy was offered', async () => {
      const a = row('a.dem');
      themedConfirm.mockResolvedValueOnce(true);
      await setUp([a], { isInUse: () => true }).offerIdenticalCopies([{ demo: { path: 'E:/a2.dem' }, sameAs: a, queued: true }], true);
      expect(themedConfirm).toHaveBeenCalledTimes(1);
      expect(a.path).toBe('C:/old/a.dem');
      expect(showToast.mock.calls.map(([text]) => text)).toEqual([STRINGS.MAIN.demosInUse(['a.dem'])]);
    });

    it("moves on the answer to Start Capture Batch's own question, and to a review's", async () => {
      const [a, b] = [missingRow('a.dem'), missingRow('b.dem')];
      a.streaks = [{ selected: true }];
      const offerOthers = vi.fn();
      const app = setUp([a, b], { offerOthers, isInUse: (_demo, { forReview = false } = {}) => !forReview });
      locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: 'E:/a.dem' }]);
      themedConfirm.mockResolvedValueOnce(true);
      matchDemoFiles.mockResolvedValue(['same']);
      changedDemos.mockResolvedValueOnce([]);
      expect(await app.pickedDemosPresent()).toBe(true);
      expect(a.path).toBe('E:/a.dem');
      pickPath.mockResolvedValueOnce('E:/b.dem');
      await app.locateDemoByHand(b, { forReview: true });
      expect(offerOthers).toHaveBeenCalledWith({ from: 'C:/old/b.dem', to: 'E:/b.dem' }, { forReview: true });
      expect(b.path).toBe('E:/b.dem');
    });

    it('stays where it is on the answer to the question a project asks as it opens', async () => {
      const a = missingRow('a.dem');
      locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: 'E:/a.dem' }]);
      themedConfirm.mockResolvedValueOnce(true);
      matchDemoFiles.mockResolvedValueOnce(['same']);
      expect(await setUp([a], { isInUse: () => true }).checkMissingDemos('C:/p.dodstudio', [])).toBe(1);
      expect(a.path).toBe('C:/old/a.dem');
      expect(showToast.mock.calls[0][0]).toBe(STRINGS.MAIN.demosInUse(['a.dem']));
    });

    it('is refused before a file is picked', async () => {
      const a = missingRow('a.dem');
      await setUp([a], { isInUse: (d) => d === a }).locateDemoByHand(a);
      expect(pickPath).not.toHaveBeenCalled();
      expect(showToast.mock.calls.map(([text, type]) => [text, type])).toEqual([[STRINGS.MAIN.demosInUse(['a.dem']), 'error']]);
    });

    it.each([['same'], ['different'], ['different_end']])('keeps its file when that began while a file was picked and read (%s)', async (match) => {
      const a = missingRow('a.dem');
      let used = false;
      pickPath.mockResolvedValueOnce('E:/new/a.dem');
      matchDemoFiles.mockImplementationOnce(async () => { used = true; return [match]; });
      themedConfirm.mockResolvedValueOnce(true);
      const scan = vi.fn();
      await setUp([a], { scan, isInUse: () => used }).locateDemoByHand(a);
      expect(a).toMatchObject({ path: 'C:/old/a.dem', missing: true });
      expect(scan).not.toHaveBeenCalled();
      expect(showToast.mock.lastCall[0]).toBe(STRINGS.MAIN.demosInUse(['a.dem']));
    });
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

  // #1972: the size and start of the demo, another end.
  describe('a copy that ends differently', () => {
    const pickDamaged = async (use) => {
      const a = { ...missingRow('a.dem'), file_tail: 'e1' };
      const [offerOthers, onRelocated] = [vi.fn(async () => {}), vi.fn(async () => {})];
      const app = setUp([a], { offerOthers, onRelocated });
      pickPath.mockResolvedValueOnce('E:/new/a.dem');
      matchDemoFiles.mockResolvedValueOnce(['different_end']);
      themedConfirm.mockResolvedValueOnce(use);
      await app.locateDemoByHand(a);
      return { a, offerOthers, onRelocated };
    };

    it('is used on a yes, and not called changed after', async () => {
      const { a, offerOthers, onRelocated } = await pickDamaged(true);
      expect(matchDemoFiles).toHaveBeenCalledWith([{ path: 'E:/new/a.dem', file_key: 'k-a.dem', file_tail: 'e1', cut_off: false }]);
      expect(themedConfirm.mock.calls[0][0]).toContain('it ends differently');
      expect(a).toMatchObject({ path: 'E:/new/a.dem', missing: false });
      expect(a.file_tail).toBeUndefined();
      expect(offerOthers).toHaveBeenCalled();
      // The move still names the demo's own end, so the analyzer cache entry
      // of the whole demo doesn't follow it to the copy.
      expect(onRelocated.mock.calls[0][0][0]).toMatchObject({ to: 'E:/new/a.dem', file_tail: 'e1' });
    });

    it('is left on a no', async () => {
      const { a, offerOthers } = await pickDamaged(false);
      expect(a).toMatchObject({ path: 'C:/old/a.dem', missing: true, file_tail: 'e1' });
      expect(offerOthers).not.toHaveBeenCalled();
    });

    it('found by a search and damaged since is not used', async () => {
      const a = { ...missingRow('a.dem', 'E:/a.dem'), file_tail: 'e1' };
      matchDemoFiles.mockResolvedValueOnce(['different_end']);
      expect(await setUp([a]).relocateFound([a])).toEqual({ used: [], gone: ['a.dem'] });
      expect(a.path).toBe('C:/old/a.dem');
    });
  });

  // The row's own scan is the one in doubt (#1972): the pick may be the whole demo.
  describe('another file for a row last scanned from a damaged one', () => {
    const pickFor = async (more, match, use) => {
      const a = { ...missingRow('a.dem'), file_tail: 'bad', ...more };
      const [scan, removeDemo, offerOthers] = [vi.fn(async () => {}), vi.fn(), vi.fn(async () => {})];
      const app = setUp([a], { scan, removeDemo, offerOthers });
      pickPath.mockResolvedValueOnce('E:/new/a.dem');
      matchDemoFiles.mockResolvedValueOnce([match]);
      themedConfirm.mockResolvedValueOnce(use);
      await app.locateDemoByHand(a);
      return { a, scan, removeDemo, offerOthers };
    };
    const damage = { bytes_unread: 900000 };
    const aside = () => [{ notes: 'n', source_demo: 'C:/old/a.dem', uid: 'old' }];

    it.each([['different_end'], ['different']])('is scanned in the row\'s place, its work kept (%s)', async (match) => {
      const { a, scan, removeDemo, offerOthers } = await pickFor({ damage, setAside: aside() }, match, true);
      const [text, { title }] = themedConfirm.mock.calls[0];
      expect(text).toContain('which was damaged');
      const sameStart = match === 'different_end';
      expect(title).toBe(sameStart ? 'Another copy of this demo' : 'Another file for this demo');
      expect(text.includes('Its size or start is different')).toBe(!sameStart);
      expect(removeDemo).not.toHaveBeenCalled();
      // The old end stays, or the scan would take the row for this file's.
      expect(a).toMatchObject({ path: 'E:/new/a.dem', file_tail: 'bad' });
      expect(a.setAside).toEqual([{ notes: 'n', source_demo: 'E:/new/a.dem', uid: undefined }]);
      expect(scan).toHaveBeenCalledWith(['E:/new/a.dem']);
      expect(offerOthers).toHaveBeenCalledWith({ from: 'C:/old/a.dem', to: 'E:/new/a.dem' }, undefined);
    });

    it('is asked about for work set aside alone, and left on a no', async () => {
      const { a, scan } = await pickFor({ setAside: aside() }, 'different_end', false);
      expect(themedConfirm.mock.calls[0][0]).toContain("couldn't be matched to all your marks");
      expect(a.path).toBe('C:/old/a.dem');
      expect(scan).not.toHaveBeenCalled();
    });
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

// Locate… with the pick or the check held open while `meanwhile` happens.
describe('Locate… when the queue changes meanwhile', () => {
  const held = () => {
    let resolve;
    const promise = new Promise((r) => { resolve = r; });
    return { promise, resolve };
  };

  it.each([['with a key', 'k-a.dem'], ['without one', '']])('a row %s that left while the file was picked is left alone', async (_, key) => {
    const a = { ...missingRow('a.dem'), file_key: key };
    const demos = [a];
    const pick = held();
    const refreshQueue = vi.fn();
    pickPath.mockReturnValueOnce(pick.promise);
    const done = setUp(demos, { refreshQueue }).locateDemoByHand(a);
    demos.pop();
    pick.resolve('E:/a.dem');
    await done;
    expect(a.path).toBe('C:/old/a.dem');
    expect(matchDemoFiles).not.toHaveBeenCalled();
    expect(refreshQueue).not.toHaveBeenCalled();
  });

  it.each([
    ['the row left', (demos) => demos.splice(0, 1)],
    ['the row was pointed elsewhere', (demos) => { demos[0].path = 'F:/a.dem'; }],
    ['a scan added the file as its own row', (demos) => demos.push({ name: 'a.dem', path: 'e:/new/A.dem' })],
  ])('%s while the file was checked: the row is not pointed at it', async (_, meanwhile) => {
    const a = missingRow('a.dem');
    const demos = [a];
    const check = held();
    const offerOthers = vi.fn();
    pickPath.mockResolvedValueOnce('E:/new/a.dem');
    matchDemoFiles.mockReturnValueOnce(check.promise);
    const done = setUp(demos, { offerOthers }).locateDemoByHand(a);
    await settle();
    meanwhile(demos);
    check.resolve(['same']);
    await done;
    expect(a.path).not.toBe('E:/new/a.dem');
    expect(offerOthers).not.toHaveBeenCalled();
  });

  it('a row that left during the Different file question is not replaced', async () => {
    const a = missingRow('a.dem');
    const demos = [a];
    const question = held();
    const [scan, removeDemo] = [vi.fn(), vi.fn()];
    pickPath.mockResolvedValueOnce('E:/new/other.dem');
    matchDemoFiles.mockResolvedValueOnce(['different']);
    themedConfirm.mockReturnValueOnce(question.promise);
    const done = setUp(demos, { scan, removeDemo }).locateDemoByHand(a);
    await settle();
    demos.pop();
    question.resolve(true);
    await done;
    expect(removeDemo).not.toHaveBeenCalled();
    expect(scan).not.toHaveBeenCalled();
  });
});

describe('the question when a project opens', () => {
  const found = (demo) => ({ path: demo.path, candidate: `E:/${demo.name}` });
  const names = () => showToast.mock.calls.map((c) => c[0]).join(' | ');

  // Opens a project whose demos were all found elsewhere; `meanwhile` happens
  // while the question is up, and the answer is Use new locations.
  async function open(demos, { meanwhile = () => {}, match = demos.map(() => 'same') } = {}) {
    const refreshQueue = vi.fn();
    const app = setUp(demos, { refreshQueue });
    locateMissingDemos.mockResolvedValueOnce(demos.map(found));
    matchDemoFiles.mockResolvedValueOnce(match);
    themedConfirm.mockImplementationOnce(async () => {
      meanwhile();
      return true;
    });
    return { left: await app.checkMissingDemos('C:/p.dodstudio', []), refreshQueue };
  }

  it('Use new locations moves the rows and marks the project changed', async () => {
    const [a, b] = [row('a.dem'), row('b.dem')];
    const { left, refreshQueue } = await open([a, b]);
    expect([a.path, b.path]).toEqual(['E:/a.dem', 'E:/b.dem']);
    expect(left).toBe(0);
    expect(refreshQueue).toHaveBeenCalledWith(true);
    expect(names()).toBe('Updated the location of 2 moved demos.');
  });

  it('a file that changed while it was open is not used, and is named', async () => {
    const [a, b] = [row('a.dem'), row('b.dem')];
    const { left } = await open([a, b], { match: ['different', 'same'] });
    expect([a.path, a.missing, a.foundAt]).toEqual(['C:/old/a.dem', true, null]);
    expect(b.path).toBe('E:/b.dem');
    expect(left).toBe(1);
    expect(names()).toContain('Not used: a.dem.');
  });

  it('leaves alone a row that left, one pointed elsewhere, and one whose file another row took', async () => {
    const demos = ['a.dem', 'b.dem', 'c.dem'].map((n) => row(n));
    const [a, b, c] = demos;
    await open(demos, {
      meanwhile: () => {
        demos.splice(0, 1);
        b.path = 'F:/b.dem';
        demos.push(row('x.dem', { path: 'e:/C.dem' }));
      },
      match: ['same'],
    });
    expect([a.path, b.path, c.path]).toEqual(['C:/old/a.dem', 'F:/b.dem', 'C:/old/c.dem']);
    expect([a.missing, b.missing, c.missing]).toEqual([undefined, undefined, true]);
  });

  it('counts and names only the rows still in the queue', async () => {
    const demos = ['a.dem', 'b.dem', 'c.dem'].map((n) => row(n));
    locateMissingDemos.mockResolvedValueOnce([{ path: demos[0].path }, { path: demos[1].path }, found(demos[2])]);
    themedConfirm.mockImplementationOnce(async () => {
      demos.splice(0, 1);
      return false;
    });
    expect(await setUp(demos).checkMissingDemos('C:/p.dodstudio', [])).toBe(2);
    expect(names()).toContain('1 demo in this project could not be found: b.dem. Its highlights can\'t be captured until it\'s back.');
  });

  it('does not count a row that left while its file was read again', async () => {
    const demos = [row('a.dem'), row('b.dem')];
    locateMissingDemos.mockResolvedValueOnce(demos.map(found));
    themedConfirm.mockResolvedValueOnce(true);
    matchDemoFiles.mockImplementationOnce(async () => {
      demos.splice(0, 1);
      return ['different', 'different'];
    });
    expect(await setUp(demos).checkMissingDemos('C:/p.dodstudio', [])).toBe(1);
  });

  it('passes on when the folder search starts', async () => {
    locateMissingDemos.mockResolvedValueOnce([]);
    const onSearch = vi.fn();
    await setUp([row('a.dem')]).checkMissingDemos('C:/p.dodstudio', [], undefined, { onSearch });
    expect(locateMissingDemos.mock.calls.at(-1)[2].onSearch).toBe(onSearch);
  });

  it('says when a demo may be a file in the cloud', async () => {
    const a = row('a.dem');
    locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: null, online_only: true }]);
    await setUp([a]).checkMissingDemos('C:/p.dodstudio', []);
    expect(names()).toContain('A file that may be a missing demo is in the cloud');
  });

  it('says when only a damaged copy of a demo was found (#1972)', async () => {
    const a = row('a.dem');
    locateMissingDemos.mockResolvedValueOnce([{ path: a.path, candidate: null, ends_differ: true }]);
    await setUp([a]).checkMissingDemos('C:/p.dodstudio', []);
    expect(names()).toContain('The file found for a missing demo starts like it but ends differently, so one of the two is damaged');
  });
});

describe('Start Capture Batch', () => {
  const picked = () => row('a.dem', { streaks: [{ selected: true }] });

  // Null, not false: nothing is known to be missing.
  it('does not start when its check failed, and says so', async () => {
    locateMissingDemos.mockResolvedValueOnce(null);
    expect(await setUp([picked()]).pickedDemosPresent()).toBeNull();
    expect(showToast.mock.calls[0][0]).toContain("the batch wasn't started");
    expect(changedDemos).not.toHaveBeenCalled();
  });

  it('asks about a demo scanned cut off before its end as one a fuller file can replace (#2059)', async () => {
    locateMissingDemos.mockResolvedValueOnce([]);
    changedDemos.mockResolvedValueOnce([]);
    await setUp([picked(), { ...picked(), path: 'C:/old/cut.dem', lost_directory: true }]).pickedDemosPresent();
    expect(changedDemos.mock.lastCall[0].map((d) => d.cut_off)).toEqual([false, true]);
  });

  it.each([[true, 1], [false, 0]])('stops for a changed demo with null, not as for a missing one (Rescan: %s)', async (rescan, scans) => {
    locateMissingDemos.mockResolvedValueOnce([]);
    changedDemos.mockResolvedValueOnce(['C:/old/a.dem']);
    themedConfirm.mockResolvedValueOnce(rescan);
    const scan = vi.fn();
    expect(await setUp([picked()], { scan }).pickedDemosPresent()).toBeNull();
    expect(scan).toHaveBeenCalledTimes(scans);
  });

  it('starts when every picked demo is there and unchanged', async () => {
    locateMissingDemos.mockResolvedValueOnce([]);
    changedDemos.mockResolvedValueOnce([]);
    expect(await setUp([picked()]).pickedDemosPresent()).toBe(true);
    expect(showToast).not.toHaveBeenCalled();
  });
});

describe('a demo switched to a copy while its split runs', () => {
  it('stays known as being split under its new path (#2137)', async () => {
    const a = row('a.dem');
    const end = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    themedConfirm.mockResolvedValueOnce(true);
    await setUp([a]).offerIdenticalCopies([{ demo: { path: 'E:/a copy.dem' }, sameAs: a, queued: true }], true);
    expect(a.path).toBe('E:/a copy.dem');
    expect(demoJobOf(a)).toBe(DEMO_JOB.SPLIT);
    end();
    expect(demoJobOf(a)).toBeNull();
  });
});

// A relocated row's analyzer cache entry follows it and the queue is grouped
// again, so its match and half come back without a scan (#1973).
describe('a relocated row is handed on for its match and half', () => {
  it('Use found copy hands on the rows it moved, and not the ones it left', async () => {
    const [a, b] = [missingRow('a.dem', 'E:/a.dem'), missingRow('b.dem', 'E:/b.dem')];
    const onRelocated = vi.fn(async () => {});
    const app = setUp([a, b], { onRelocated });
    matchDemoFiles.mockResolvedValueOnce(['same', 'different']);
    await app.relocateFound([a, b]);
    expect(onRelocated).toHaveBeenCalledWith([{ from: 'C:/old/a.dem', to: 'E:/a.dem', file_key: 'k-a.dem', cut_off: false }]);
  });

  it('Locate… hands on the row it moved', async () => {
    const a = missingRow('a.dem');
    const onRelocated = vi.fn(async () => {});
    const app = setUp([a], { onRelocated });
    pickPath.mockResolvedValueOnce('E:/new/a.dem');
    matchDemoFiles.mockResolvedValueOnce(['same']);
    await app.locateDemoByHand(a);
    expect(onRelocated).toHaveBeenCalledWith([{ from: 'C:/old/a.dem', to: 'E:/new/a.dem', file_key: 'k-a.dem', cut_off: false }]);
  });

  it('a switch to identical copies hands on every row it moved', async () => {
    const a = row('a.dem');
    const onRelocated = vi.fn(async () => {});
    const app = setUp([a], { onRelocated });
    themedConfirm.mockResolvedValueOnce(true);
    await app.offerIdenticalCopies([{ demo: { path: 'E:/a copy.dem' }, sameAs: a, queued: true }], true);
    expect(onRelocated).toHaveBeenCalledWith([{ from: 'C:/old/a.dem', to: 'E:/a copy.dem', file_key: 'k-a.dem', cut_off: false }]);
  });

  it('nothing is handed on when no row moved', async () => {
    const a = missingRow('a.dem', 'E:/a.dem');
    const onRelocated = vi.fn(async () => {});
    matchDemoFiles.mockResolvedValueOnce(['different']);
    await setUp([a], { onRelocated }).relocateFound([a]);
    expect(onRelocated).not.toHaveBeenCalled();
  });
});

describe('identical copies from scans that end close together (#2130)', () => {
  /** themedConfirm as the app's one dialog: a call answers the open one with
   *  its replacedAnswer, when it gave one, and isThemedConfirmOpen follows it. */
  function oneDialog() {
    let open = null;
    themedConfirm.mockImplementation((message, options = {}) => new Promise((resolve) => {
      if (open && open.options.replacedAnswer !== undefined) open.resolve(open.options.replacedAnswer);
      open = { message, options, resolve };
    }));
    isThemedConfirmOpen.mockImplementation(() => open !== null);
    return {
      shown: () => open,
      answer: (a) => {
        const answered = open;
        open = null;
        answered.resolve(a);
      },
    };
  }
  const copy = (name, sameAs) => ({ demo: { path: `E:/split/${name}` }, sameAs, queued: true });

  it('two splits in a row ask one question listing both copies, and Use switches both rows', async () => {
    const dialog = oneDialog();
    const [a, b] = [row('a.dem'), row('b.dem')];
    const refreshQueue = vi.fn();
    const app = setUp([a, b], { refreshQueue });
    const first = app.offerIdenticalCopies([copy('a_1.dem', a)], true);
    await settle();
    const second = app.offerIdenticalCopies([copy('b_1.dem', b)], true);
    await settle();
    expect(dialog.shown().options.details.map((d) => d.title)).toEqual(['E:/split/a_1.dem', 'E:/split/b_1.dem']);
    dialog.answer(true);
    await Promise.all([first, second]);
    expect([a.path, b.path]).toEqual(['E:/split/a_1.dem', 'E:/split/b_1.dem']);
    expect(refreshQueue).toHaveBeenCalledExactlyOnceWith(true);
    expect(showToast).toHaveBeenCalledExactlyOnceWith('Updated the location of 2 moved demos.', 'success');
  });

  it('Keep leaves both rows as they are, and both splits go on', async () => {
    const dialog = oneDialog();
    const [a, b] = [row('a.dem'), row('b.dem')];
    const app = setUp([a, b]);
    const first = app.offerIdenticalCopies([copy('a_1.dem', a)], true);
    await settle();
    const second = app.offerIdenticalCopies([copy('b_1.dem', b)], true);
    await settle();
    dialog.answer(false);
    await Promise.all([first, second]);
    expect([a.path, b.path]).toEqual(['C:/old/a.dem', 'C:/old/b.dem']);
  });

  it('copies of each other from two scans are listed in one notice', async () => {
    const dialog = oneDialog();
    const kept = (name) => ({ name, path: `E:/split/${name}` });
    const [x, y] = [kept('x.dem'), kept('y.dem')];
    const app = setUp([]);
    const first = app.offerIdenticalCopies([{ demo: { path: 'E:/split/x copy.dem' }, sameAs: x, queued: false }], true);
    await settle();
    const second = app.offerIdenticalCopies([{ demo: { path: 'E:/split/y copy.dem' }, sameAs: y, queued: false }], true);
    await settle();
    expect(dialog.shown().options.details.map((d) => d.primary)).toEqual(['x.dem', 'y.dem']);
    dialog.answer(true);
    await Promise.all([first, second]);
  });

  it('a row that left the queue before Use is not relocated, and the toast counts only the rows that moved', async () => {
    const dialog = oneDialog();
    const [a, b] = [row('a.dem'), row('b.dem')];
    const demos = [a, b];
    const app = setUp(demos);
    const asked = app.offerIdenticalCopies([copy('a_1.dem', a), copy('b_1.dem', b)], true);
    await settle();
    expect(dialog.shown().options.details).toHaveLength(2);
    demos.splice(0, 1);
    dialog.answer(true);
    await asked;
    expect([a.path, b.path]).toEqual(['C:/old/a.dem', 'E:/split/b_1.dem']);
    expect(renameDemoInTakeIndex).toHaveBeenCalledTimes(1);
    expect(showToast).toHaveBeenCalledExactlyOnceWith('Updated the location of 1 moved demo.', 'success');
  });

  it("one scan's copies notice and another scan's switch question wait for each other, and both scans go on", async () => {
    const dialog = oneDialog();
    const b = row('b.dem');
    const x = { name: 'x.dem', path: 'E:/split/x.dem' };
    const app = setUp([b]);
    const first = app.offerIdenticalCopies([{ demo: { path: 'E:/split/x copy.dem' }, sameAs: x, queued: false }], true);
    await settle();
    const second = app.offerIdenticalCopies([copy('b_1.dem', b)], true);
    await settle();
    expect(dialog.shown().options.title).toBe('Identical copies picked');
    dialog.answer(true);
    await first;
    await vi.waitFor(() => expect(dialog.shown()?.options.title).toBe('Already in the queue'));
    expect(themedConfirm.mock.calls.map(([, options]) => options.title)).toEqual(['Identical copies picked', 'Already in the queue']);
    dialog.answer(true);
    await second;
    expect(b.path).toBe('E:/split/b_1.dem');
  });

  it('a second copy of a row already offered is named on its entry', () => {
    const a = row('a.dem');
    const merged = mergeOffered([{ ...copy('a_1.dem', a), others: [] }], [{ ...copy('a_1 (2).dem', a), others: ['a_1 (3).dem'] }]);
    expect(merged).toHaveLength(1);
    expect(merged[0].others).toEqual(['a_1 (2).dem', 'a_1 (3).dem']);
  });

  it('copies left out of one kept demo are listed on one entry', () => {
    const x = { path: 'E:/x.dem' };
    const y = { path: 'E:/y.dem' };
    expect(mergeKeptGroups([[x, ['x1.dem']]], [[x, ['x2.dem']], [y, ['y1.dem']]])).toEqual([[x, ['x1.dem', 'x2.dem']], [y, ['y1.dem']]]);
  });
});

describe('useLocalCopies (#1993)', () => {
  it('points a row, its highlights and its takes at the copy, and marks the project changed', () => {
    const a = row('a.dem', { streaks: [{ source_demo: 'C:/old/a.dem', uid: 'old' }] });
    const refreshQueue = vi.fn();
    const onRelocated = vi.fn();
    const app = setUp([a], { refreshQueue, onRelocated });
    expect(app.useLocalCopies([{ demo: a, from: 'C:/old/a.dem', to: 'D:/dod/a (2).dem' }])).toBe(1);
    expect(a).toMatchObject({ path: 'D:/dod/a (2).dem', name: 'a (2).dem' });
    expect(a.streaks[0]).toEqual({ source_demo: 'D:/dod/a (2).dem', uid: undefined });
    expect(renameDemoInTakeIndex).toHaveBeenCalledWith({}, 'C:/old/a.dem', 'D:/dod/a (2).dem');
    expect(refreshQueue).toHaveBeenCalledWith(true);
    expect(onRelocated).toHaveBeenCalledWith([{ from: 'C:/old/a.dem', to: 'D:/dod/a (2).dem', file_key: 'k-a.dem', cut_off: false }]);
  });

  it('leaves a row that left the queue or moved meanwhile, and a copy another row uses', () => {
    const [gone, moved, a, b] = ['gone.dem', 'moved.dem', 'a.dem', 'b.dem'].map((n) => row(n));
    const refreshQueue = vi.fn();
    const app = setUp([moved, a, b], { refreshQueue });
    expect(app.useLocalCopies([
      { demo: gone, from: gone.path, to: 'D:/dod/gone.dem' },
      { demo: moved, from: 'C:/elsewhere/moved.dem', to: 'D:/dod/moved.dem' },
      { demo: a, from: a.path, to: b.path },
    ])).toBe(0);
    expect([gone, moved, a].map((d) => d.path)).toEqual(['C:/old/gone.dem', 'C:/old/moved.dem', 'C:/old/a.dem']);
    expect(refreshQueue).not.toHaveBeenCalled();
  });
});
