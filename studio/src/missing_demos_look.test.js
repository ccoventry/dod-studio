import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ isPickingPath: vi.fn(() => false) }));

const { createMissingDemosLook } = await import('./missing_demos_look.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { isPickingPath } = await import('./pick_path.js');

const missing = (name) => ({ name, path: `G:/cloud/${name}`, file_key: `k-${name}`, missing: true, foundAt: null });
const toasts = () => showToast.mock.calls.map((c) => c[0]);
const logged = () => logFrontendEvent.mock.calls.map((c) => c[0]);
const settle = async () => { for (let i = 0; i < 30; i += 1) await Promise.resolve(); };
const deferred = () => {
  let resolve;
  const promise = new Promise((r) => { resolve = r; });
  return { promise, resolve };
};

// The queue, the files in their old place (`onDisk`) and those that moved
// (`moved`, old path to new), with small stand-ins for project_demos.js.
// `unfound` is what the search says of a demo it found nothing for. A wait for
// a dialog that never ends fails the test instead of hanging it.
function setUp(demos, { onDisk = [], moved = {}, unfound = {}, wait = async () => {}, ...more } = {}) {
  let waits = 0;
  const disk = new Set(onDisk);
  const projectDemos = {
    lookForMoved: vi.fn(async (rows) => {
      const back = rows.filter((d) => disk.has(d.path));
      back.forEach((d) => { d.missing = false; });
      const gone = rows.filter((d) => !back.includes(d));
      gone.forEach((d) => {
        d.foundAt = moved[d.path] || null;
        d.onlineOnly = !d.foundAt && unfound.online_only === true;
        d.searchStopped = !d.foundAt && unfound.search_stopped_early === true;
        d.damagedFound = !d.foundAt && unfound.ends_differ === true;
      });
      return {
        found: gone.filter((d) => d.foundAt),
        unfound: gone.filter((d) => !d.foundAt).map((demo) => ({ demo, path: demo.path, ...unfound })),
        back,
      };
    }),
    relocateFound: vi.fn(async (rows) => {
      rows.forEach((d) => Object.assign(d, { path: d.foundAt, missing: false, foundAt: null }));
      return { used: rows, gone: [] };
    }),
  };
  const app = {
    getDemos: () => demos,
    projectDemos,
    refreshQueue: vi.fn(),
    redrawLine: vi.fn(),
    onReturned: vi.fn(),
    ask: vi.fn(async (entries) => entries.map((_, i) => i)),
    progress: { begin: vi.fn(() => ({})), show: vi.fn(), end: vi.fn() },
    isDialogOpen: () => false,
    wait: async () => {
      waits += 1;
      if (waits > 20) throw new Error('still waiting for a dialog');
      await wait();
    },
    now: () => 0,
    ...more,
  };
  return { app, projectDemos, look: createMissingDemosLook(app) };
}

beforeEach(() => vi.clearAllMocks());

describe('Look again', () => {
  it('says how many are back and how many are still missing, and logs the counts', async () => {
    const demos = ['a', 'b', 'c'].map((n) => missing(`${n}.dem`));
    const { app, look } = setUp(demos, { onDisk: [demos[0].path, demos[1].path] });
    await look.lookAgain();
    expect(toasts()).toEqual(['2 demos are back, 1 still missing.']);
    expect(app.onReturned.mock.calls).toEqual([[[demos[0], demos[1]]]]);
    expect(logged()[0]).toContain('Look again: 3 missing demos');
    expect(logged().at(-1)).toContain('2 back, 0 at a new place, 1 still missing');
  });

  // Each call waits for a drive that doesn't answer.
  it('asks the disk once, for the files in their place and the moved ones together', async () => {
    const demos = ['a', 'b'].map((n) => missing(`${n}.dem`));
    const { projectDemos, look } = setUp(demos, { onDisk: [demos[0].path] });
    await look.lookAgain();
    expect(projectDemos.lookForMoved).toHaveBeenCalledTimes(1);
    expect(projectDemos.lookForMoved.mock.calls[0][0]).toEqual(demos);
  });

  it('for one row asks about that row only', async () => {
    const [a, b] = [missing('a.dem'), missing('b.dem')];
    const { projectDemos, look } = setUp([a, b], { onDisk: [a.path, b.path] });
    await look.lookAgain(a);
    expect(projectDemos.lookForMoved.mock.calls[0][0]).toEqual([a]);
    expect([a.missing, b.missing]).toEqual([false, true]);
    expect(toasts()).toEqual(['a.dem is back.']);
  });

  it("gives the focus back to the line's Look again, or the queue once the line has gone (#2420)", async () => {
    const demos = [missing('a.dem')];
    const { app, look } = setUp(demos, { moved: { 'G:/cloud/a.dem': 'E:/a.dem' } });
    await look.lookAgain();
    const button = { id: 'look-again-btn', isConnected: true, getClientRects: () => [{}] };
    const table = {
      id: 'master-demo-table', tabIndex: 0, isConnected: true, getClientRects: () => [{}],
      addEventListener: (type, fn) => { table[type] = fn; }, removeEventListener: () => {}, removeAttribute: vi.fn(),
    };
    const saved = globalThis.document;
    globalThis.document = { querySelector: (sel) => ({ '#look-again-btn': button, '#master-demo-table': table })[sel] ?? null };
    try {
      const { returnTo } = app.ask.mock.calls[0][1];
      // The line's Look again is on screen: the table is left as it was, so
      // a click on it doesn't take the focus for the rest of the session.
      expect(returnTo()).toEqual([button]);
      expect(table.tabIndex).toBe(0);
      // The line has gone: the table, focusable from code, as Needs
      // attention's close does.
      button.isConnected = false;
      expect(returnTo()).toEqual([table]);
      expect(table.tabIndex).toBe(-1);
      table.blur();
      expect(table.removeAttribute).toHaveBeenCalledWith('tabindex');
    } finally {
      globalThis.document = saved;
    }
  });

  it('moves only the demos that were ticked', async () => {
    const demos = ['a', 'b'].map((n) => missing(`${n}.dem`));
    const { app, projectDemos, look } = setUp(demos, {
      moved: { 'G:/cloud/a.dem': 'E:/a.dem', 'G:/cloud/b.dem': 'E:/b.dem' }, ask: vi.fn(async () => [1]),
    });
    await look.lookAgain();
    expect(projectDemos.relocateFound).toHaveBeenCalledWith([demos[1]], undefined);
    expect(demos[0].missing).toBe(true);
    expect(app.onReturned).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain('1 demo found in a new place, 1 still missing.');
    expect(toasts()[0]).toContain('A copy was found: use the Use found copy button on its row.');
  });

  it('runs once at a time', async () => {
    const answer = deferred();
    const { projectDemos, look } = setUp([missing('a.dem')]);
    projectDemos.lookForMoved.mockReturnValueOnce(answer.promise);
    const first = look.lookAgain();
    await settle();
    expect(look.isLooking()).toBe(true);
    await look.lookAgain();
    expect(projectDemos.lookForMoved).toHaveBeenCalledTimes(1);
    answer.resolve({ found: [], unfound: [], back: [] });
    await first;
    expect(look.isLooking()).toBe(false);
  });

  it('waits for the look on focus the same click started, and counts what that found', async () => {
    const a = missing('a.dem');
    const { projectDemos, look } = setUp([a], { focusLookDone: async () => { a.missing = false; } });
    await look.lookAgain();
    expect(toasts()).toEqual(['1 demo is back.']);
    expect(projectDemos.lookForMoved).not.toHaveBeenCalled();
  });

  it('names its steps, and counts without drawing the queue again', async () => {
    const { app, projectDemos, look } = setUp([missing('a.dem'), missing('b.dem')]);
    const shown = [];
    projectDemos.lookForMoved.mockImplementationOnce(async (rows, { onSearch, onSamePlace }) => {
      shown.push(look.stepText());
      onSearch(2);
      shown.push(look.stepText());
      const drawn = app.refreshQueue.mock.calls.length;
      onSamePlace({ done: 1, total: 2 });
      shown.push(look.stepText());
      onSamePlace({ done: 2, total: 2 });
      shown.push(look.stepText());
      expect(app.refreshQueue).toHaveBeenCalledTimes(drawn);
      expect(app.redrawLine).toHaveBeenCalledTimes(2);
      return { found: [], unfound: [], back: [] };
    });
    await look.lookAgain();
    const searching = "Searching the project's folders for 2 demos…";
    expect(shown).toEqual([
      'Checking where the 2 missing demos were…', searching, 'Looking beside the demo you located… 1 of 2', searching,
    ]);
    expect(app.progress.show.mock.calls.map((c) => c[1].text)).toEqual(shown.slice(1));
  });

  it('another project opened meanwhile: changes and says nothing, and its own look can run', async () => {
    const a = missing('a.dem');
    const demos = [a];
    const answer = deferred();
    const { app, projectDemos, look } = setUp(demos, { onDisk: [a.path] });
    projectDemos.lookForMoved.mockReturnValueOnce(answer.promise);
    const first = look.lookAgain();
    await settle();
    const other = missing('a.dem');
    demos.splice(0, 1, other);
    await look.lookAgain();
    expect(other.missing).toBe(false);
    expect(toasts()).toEqual(['1 demo is back.']);
    answer.resolve({ found: [], unfound: [], back: [] });
    await first;
    expect(toasts()).toHaveLength(1);
    expect(app.ask).not.toHaveBeenCalled();
    expect(look.isLooking()).toBe(false);
  });

  it("the old project's look ending leaves the new project's look running", async () => {
    const demos = [missing('a.dem')];
    const [old, current] = [deferred(), deferred()];
    const { projectDemos, look } = setUp(demos);
    projectDemos.lookForMoved.mockReturnValueOnce(old.promise).mockReturnValueOnce(current.promise);
    const first = look.lookAgain();
    await settle();
    demos.splice(0, 1, missing('b.dem'));
    const second = look.lookAgain();
    await settle();
    old.resolve({ found: [], unfound: [], back: [] });
    await first;
    expect(look.isLooking()).toBe(true);
    current.resolve({ found: [], unfound: [], back: [] });
    await second;
    expect(look.isLooking()).toBe(false);
  });

  it('is refused while a project opens', async () => {
    const { projectDemos, look } = setUp([missing('a.dem')], { isOpening: () => true });
    await look.lookAgain();
    expect(projectDemos.lookForMoved).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain('still opening');
  });

  it('asks and says nothing when a project started opening meanwhile', async () => {
    const a = missing('a.dem');
    let opening = false;
    const { app, look } = setUp([a], {
      moved: { [a.path]: 'E:/a.dem' }, isOpening: () => opening, focusLookDone: async () => { opening = true; },
    });
    await look.lookAgain();
    expect(app.ask).not.toHaveBeenCalled();
    expect(toasts()).toEqual([]);
  });

  it('asks and changes nothing while a capture batch runs, and says where the copies are', async () => {
    const a = missing('a.dem');
    const { app, projectDemos, look } = setUp([a], { moved: { [a.path]: 'E:/a.dem' }, isHeld: () => true });
    await look.lookAgain();
    expect(app.ask).not.toHaveBeenCalled();
    expect(projectDemos.relocateFound).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain("A capture batch is running, so what was found elsewhere wasn't offered.");
    expect(toasts()[0]).toContain('A copy was found');
  });

  it('a check that failed says so and leaves every row missing', async () => {
    const a = missing('a.dem');
    const { projectDemos, look } = setUp([a]);
    projectDemos.lookForMoved.mockResolvedValueOnce(null);
    await look.lookAgain();
    expect(a.missing).toBe(true);
    expect(toasts()).toEqual(["Couldn't look for the missing demos. Try again."]);
    expect(look.isLooking()).toBe(false);
  });

  it('says when found files could not be checked again', async () => {
    const a = missing('a.dem');
    const { projectDemos, look } = setUp([a], { moved: { [a.path]: 'E:/a.dem' } });
    projectDemos.relocateFound.mockResolvedValueOnce(null);
    await look.lookAgain();
    expect(toasts()[0]).toContain("Couldn't check the files that were found");
  });

  it('names a found file that could not be used any more', async () => {
    const [a, b] = [missing('a.dem'), missing('b.dem')];
    const { projectDemos, look } = setUp([a, b], { moved: { [a.path]: 'E:/a.dem' } });
    projectDemos.relocateFound.mockImplementationOnce(async () => {
      a.foundAt = null;
      return { used: [], gone: ['a.dem'] };
    });
    await look.lookAgain();
    expect(toasts()).toEqual([
      "Not used: a.dem. Since it was found, the file moved, changed or became another row's. Use Locate… to pick it.",
      '2 demos are still missing.',
    ]);
  });

  it.each([
    ['stopped early', { search_stopped_early: true }, 'The search stopped early, so copies may be in folders it did not reach.'],
    ['left cloud files unread', { online_only: true }, 'Files that may be 2 of the missing demos are in the cloud'],
    ['found only damaged copies', { ends_differ: true }, 'The files found for 2 missing demos start like them but end differently, so one of each two is damaged'],
  ])('says when the search %s, and shows it for as long as it takes to read', async (_, unfound, note) => {
    const { look } = setUp([missing('a.dem'), missing('b.dem')], { unfound });
    await look.lookAgain();
    const [text, type, ms] = showToast.mock.calls[0];
    expect(text).toContain('2 demos are still missing.');
    expect(text).toContain(note);
    expect(type).toBe('warning');
    expect(ms).toBeGreaterThanOrEqual(text.length * 60);
  });
});

describe('the list and other dialogs', () => {
  it('waits for a dialog that is open before it asks', async () => {
    const a = missing('a.dem');
    let open = 3;
    const { app, look } = setUp([a], {
      moved: { [a.path]: 'E:/a.dem' },
      isDialogOpen: () => open > 0,
      wait: async () => {
        expect(app.ask).not.toHaveBeenCalled();
        open -= 1;
      },
    });
    await look.lookAgain();
    expect(open).toBe(0);
    expect(app.ask).toHaveBeenCalledTimes(1);
  });

  it('waits for a file picker too', async () => {
    const a = missing('a.dem');
    isPickingPath.mockReturnValueOnce(true);
    const wait = vi.fn(async () => {});
    const { app, look } = setUp([a], { moved: { [a.path]: 'E:/a.dem' }, isDialogOpen: undefined, wait });
    await look.lookAgain();
    expect(wait).toHaveBeenCalledTimes(1);
    expect(app.ask).toHaveBeenCalledTimes(1);
  });

  it('a look that found nothing says so at once, whatever dialog is open', async () => {
    const wait = vi.fn(async () => { throw new Error('waited for the dialog'); });
    const { look } = setUp([missing('a.dem')], { isDialogOpen: () => true, wait });
    await look.lookAgain();
    expect(toasts()).toEqual(['1 demo is still missing.']);
  });

  it('a project that starts opening ends the wait', async () => {
    const a = missing('a.dem');
    let opening = false;
    const { app, look } = setUp([a], {
      moved: { [a.path]: 'E:/a.dem' }, isDialogOpen: () => true, isOpening: () => opening, wait: async () => { opening = true; },
    });
    await look.lookAgain();
    expect(app.ask).not.toHaveBeenCalled();
    expect(look.isLooking()).toBe(false);
  });

  it('a batch that starts during the wait keeps it from asking', async () => {
    const a = missing('a.dem');
    let held = false;
    const { app, look } = setUp([a], {
      moved: { [a.path]: 'E:/a.dem' }, isDialogOpen: () => true, isHeld: () => held, wait: async () => { held = true; },
    });
    await look.lookAgain();
    expect(app.ask).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain('A capture batch is running');
  });

  it('leaves out rows that left the queue, came back or lost their copy during the wait', async () => {
    const demos = ['a', 'b', 'c', 'd'].map((n) => missing(`${n}.dem`));
    const [, b, c, d] = demos;
    let open = true;
    const { app, look } = setUp(demos, {
      moved: Object.fromEntries(demos.map((m) => [m.path, `E:/${m.name}`])),
      isDialogOpen: () => open,
      wait: async () => {
        open = false;
        demos.splice(0, 1);
        b.missing = false;
        c.foundAt = null;
      },
    });
    await look.lookAgain();
    expect(app.ask.mock.calls[0][0].map((e) => e.title)).toEqual(['E:/d.dem']);
    expect(d.path).toBe('E:/d.dem');
  });
});

describe('after a Locate that matched', () => {
  const located = { from: 'G:/cloud/z.dem', to: 'E:/new/z.dem' };
  const locatedRow = () => ({ name: 'z.dem', path: located.to, file_key: 'k-z' });

  it('offers the other missing demos found near it', async () => {
    const demos = ['a', 'b'].map((n) => missing(`${n}.dem`));
    const { app, projectDemos, look } = setUp(demos, { moved: { 'G:/cloud/a.dem': 'E:/new/a.dem' } });
    await look.offerOthers(located, { forReview: true });
    expect(projectDemos.lookForMoved).toHaveBeenCalledWith(demos, expect.objectContaining({ moved: located, nearMoved: true }));
    expect(projectDemos.relocateFound).toHaveBeenCalledWith([demos[0]], { forReview: true });
    expect(app.ask.mock.calls[0][0]).toHaveLength(1);
    expect(app.ask.mock.calls[0][1]).toMatchObject({ cancelLabel: 'Only this one' });
    expect(demos[0].path).toBe('E:/new/a.dem');
    expect(demos[1].missing).toBe(true);
  });

  it('counts the places it looked at, then says again what it does', async () => {
    const { projectDemos, look } = setUp([missing('a.dem')]);
    const shown = [];
    projectDemos.lookForMoved.mockImplementationOnce(async (rows, { onSamePlace }) => {
      for (const done of [0, 1]) {
        onSamePlace({ done, total: 1 });
        shown.push(look.stepText());
      }
      return { found: [], unfound: [], back: [] };
    });
    await look.offerOthers(located);
    expect(shown).toEqual(['Looking beside the demo you located… 0 of 1', 'Looking for 1 other missing demo near the one you located…']);
  });

  it('Only this one leaves the others missing', async () => {
    const a = missing('a.dem');
    const { projectDemos, look } = setUp([a], { moved: { [a.path]: 'E:/new/a.dem' }, ask: vi.fn(async () => []) });
    await look.offerOthers(located);
    expect(projectDemos.relocateFound).not.toHaveBeenCalled();
    expect(a).toMatchObject({ missing: true, foundAt: 'E:/new/a.dem' });
  });

  it('does not look when no other demo is missing, or none has a key', async () => {
    const { projectDemos, look } = setUp([{ ...missing('a.dem'), file_key: '' }]);
    await look.offerOthers(located);
    expect(projectDemos.lookForMoved).not.toHaveBeenCalled();
    expect(toasts()).toEqual([]);
  });

  it('says what is back in its place, and tells the app', async () => {
    const [a, b] = [missing('a.dem'), missing('b.dem')];
    const { app, look } = setUp([a, b], { onDisk: [a.path] });
    await look.offerOthers(located);
    expect(toasts()).toEqual(['1 demo is back, 1 still missing.']);
    expect(app.onReturned).toHaveBeenCalledWith([a]);
  });

  it.each([
    ['may be files in the cloud', { online_only: true }, 'Another missing demo may have moved along with it, but the file is in the cloud'],
    ['may be in folders it did not reach', { search_stopped_early: true }, 'The search near that demo stopped early'],
    ['have only a damaged copy there', { ends_differ: true }, 'The file found for a missing demo starts like it but ends differently, so one of the two is damaged'],
  ])('says when others %s', async (_, unfound, note) => {
    const { look } = setUp([missing('a.dem')], { unfound });
    await look.offerOthers(located);
    expect(toasts()).toHaveLength(1);
    expect(toasts()[0]).toContain(note);
  });

  it('says what to do about files in the cloud once, then only how many are left', async () => {
    const demos = ['a', 'b', 'c'].map((n) => missing(`${n}.dem`));
    const { look } = setUp(demos, { unfound: { online_only: true } });
    await look.offerOthers(located);
    demos[0].missing = false;
    await look.offerOthers(located);
    demos.push(missing('d.dem'));
    await look.offerOthers(located);
    expect(toasts()).toEqual([
      expect.stringMatching(/^3 other missing demos .* in the cloud, .* Use Locate…/),
      '2 more may have moved along with it, in the cloud.',
      // One it was never said of.
      expect.stringMatching(/^3 other missing demos .* Use Locate…/),
    ]);
  });

  it.each([
    ['a capture batch is running', { isHeld: () => true }],
    ['a project is opening', { isOpening: () => true }],
  ])('says the others were not looked for because %s', async (why, more) => {
    const { projectDemos, look } = setUp([missing('a.dem'), missing('b.dem')], more);
    await look.offerOthers(located);
    expect(projectDemos.lookForMoved).not.toHaveBeenCalled();
    expect(toasts()).toEqual([`The other 2 missing demos weren't looked for, because ${why}. Use Look again once that's over.`]);
    expect(logged()[0]).toContain(why);
  });

  it('says so when another look is running, and leaves that look alone', async () => {
    const answer = deferred();
    const { projectDemos, look } = setUp([missing('a.dem')]);
    projectDemos.lookForMoved.mockReturnValueOnce(answer.promise);
    const first = look.lookAgain();
    await settle();
    await look.offerOthers(located);
    expect(projectDemos.lookForMoved).toHaveBeenCalledTimes(1);
    expect(toasts()[0]).toContain("The other missing demo wasn't looked for, because DoD Studio was already looking");
    expect(look.isLooking()).toBe(true);
    answer.resolve({ found: [], unfound: [], back: [] });
    await first;
  });

  // The folders beside the located demo's are reached through it alone: the
  // files there may have been in the cloud, or a batch was running.
  it.each([
    ['', {}],
    [', when the others were not looked for then', { isHeld: vi.fn(() => false).mockReturnValueOnce(true) }],
  ])('Look again goes by the located demo too%s', async (_, more) => {
    const { projectDemos, look } = setUp([locatedRow(), missing('a.dem')], more);
    await look.offerOthers(located);
    await look.lookAgain();
    expect(projectDemos.lookForMoved.mock.calls.at(-1)[1].moved).toEqual(located);
    expect(projectDemos.lookForMoved.mock.calls.at(-1)[1].nearMoved).toBeUndefined();
  });

  it.each([
    ['another project was opened', (demos) => demos.splice(0, 2, locatedRow(), missing('a.dem'))],
    ['it was pointed elsewhere', (demos) => { demos[0].path = 'F:/z.dem'; }],
  ])('Look again forgets the located demo once %s', async (_, change) => {
    const demos = [locatedRow(), missing('a.dem')];
    const { projectDemos, look } = setUp(demos);
    await look.offerOthers(located);
    change(demos);
    await look.lookAgain();
    expect(projectDemos.lookForMoved.mock.calls.at(-1)[1].moved).toBeNull();
  });
});
