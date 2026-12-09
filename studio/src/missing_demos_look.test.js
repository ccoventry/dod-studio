import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { createMissingDemosLook } = await import('./missing_demos_look.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');

const missing = (name) => ({ name, path: `G:/cloud/${name}`, file_key: `k-${name}`, missing: true, foundAt: null });
const toasts = () => showToast.mock.calls.map((c) => c[0]);
const settle = async () => { for (let i = 0; i < 30; i += 1) await Promise.resolve(); };
const deferred = () => {
  let resolve;
  const promise = new Promise((r) => { resolve = r; });
  return { promise, resolve };
};

// The queue, the files in their old place (`onDisk`) and those that moved
// (`moved`, old path to new), with small stand-ins for project_demos.js.
function setUp(demos, { onDisk = [], moved = {}, ...more } = {}) {
  const disk = new Set(onDisk);
  const projectDemos = {
    markDemosBack: vi.fn((back) => {
      back.forEach((d) => { d.missing = false; });
      return back;
    }),
    lookForMoved: vi.fn(async (rows) => {
      rows.forEach((d) => { d.foundAt = moved[d.path] || null; });
      return {
        found: rows.filter((d) => d.foundAt),
        unfound: rows.filter((d) => !d.foundAt).map((demo) => ({ demo, path: demo.path })),
        back: [],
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
    onReturned: vi.fn(),
    exists: vi.fn(async (paths) => paths.map((p) => disk.has(p))),
    ask: vi.fn(async (entries) => entries.map((_, i) => i)),
    progress: { begin: vi.fn(() => ({})), show: vi.fn(), end: vi.fn() },
    isDialogOpen: () => false,
    wait: async () => {},
    now: () => 0,
    ...more,
  };
  return { app, projectDemos, look: createMissingDemosLook(app) };
}

beforeEach(() => vi.clearAllMocks());

describe('Look again', () => {
  it('says how many are back and how many are still missing, and logs the counts', async () => {
    const demos = ['a', 'b', 'c'].map((n) => missing(`${n}.dem`));
    const { app, projectDemos, look } = setUp(demos, { onDisk: [demos[0].path, demos[1].path] });
    await look.lookAgain();
    expect(toasts()).toEqual(['2 demos are back, 1 still missing.']);
    expect(projectDemos.lookForMoved.mock.calls[0][0]).toEqual([demos[2]]);
    expect(app.onReturned.mock.calls).toEqual([[[demos[0], demos[1]]]]);
    const log = logFrontendEvent.mock.calls.map((c) => c[0]);
    expect(log[0]).toContain('Look again: 3 missing demo(s)');
    expect(log.at(-1)).toContain('2 back, 0 at a new place, 1 still missing');
  });

  it('does not search when every demo is back', async () => {
    const a = missing('a.dem');
    const { projectDemos, look } = setUp([a], { onDisk: [a.path] });
    await look.lookAgain();
    expect(projectDemos.lookForMoved).not.toHaveBeenCalled();
    expect(toasts()).toEqual(['1 demo is back.']);
  });

  it('for one row asks about that row only', async () => {
    const [a, b] = [missing('a.dem'), missing('b.dem')];
    const { app, look } = setUp([a, b], { onDisk: [a.path, b.path] });
    await look.lookAgain(a);
    expect(app.exists).toHaveBeenCalledWith([a.path]);
    expect([a.missing, b.missing]).toEqual([false, true]);
    expect(toasts()).toEqual(['a.dem is back.']);
  });

  it('moves only the demos that were ticked', async () => {
    const demos = ['a', 'b'].map((n) => missing(`${n}.dem`));
    const { app, projectDemos, look } = setUp(demos, {
      moved: { 'G:/cloud/a.dem': 'E:/a.dem', 'G:/cloud/b.dem': 'E:/b.dem' }, ask: vi.fn(async () => [1]),
    });
    await look.lookAgain();
    expect(projectDemos.relocateFound).toHaveBeenCalledWith([demos[1]]);
    expect(demos[0].missing).toBe(true);
    expect(app.onReturned).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain('1 demo found in a new place, 1 still missing.');
  });

  it('runs once at a time', async () => {
    const answer = deferred();
    const { app, look } = setUp([missing('a.dem')], { exists: vi.fn(() => answer.promise) });
    const first = look.lookAgain();
    await settle();
    expect(look.isLooking()).toBe(true);
    await look.lookAgain();
    await look.offerOthers({ from: 'G:/cloud/z.dem', to: 'E:/z.dem' });
    expect(app.exists).toHaveBeenCalledTimes(1);
    answer.resolve([false]);
    await first;
    expect(look.isLooking()).toBe(false);
  });

  it('waits for the look on focus the same click started, and counts what that found', async () => {
    const a = missing('a.dem');
    const { look } = setUp([a], { focusLookDone: async () => { a.missing = false; } });
    await look.lookAgain();
    expect(toasts()).toEqual(['1 demo is back.']);
  });

  it('another project opened meanwhile: changes and says nothing, and its own look can run', async () => {
    const a = missing('a.dem');
    const demos = [a];
    const answer = deferred();
    const exists = vi.fn(async (paths) => paths.map(() => true)).mockReturnValueOnce(answer.promise);
    const { app, look } = setUp(demos, { exists });
    const first = look.lookAgain();
    await settle();
    const other = missing('a.dem');
    demos.splice(0, 1, other);
    await look.lookAgain();
    expect(other.missing).toBe(false);
    expect(toasts()).toEqual(['1 demo is back.']);
    answer.resolve([true]);
    await first;
    expect(a.missing).toBe(true);
    expect(toasts()).toHaveLength(1);
    expect(app.ask).not.toHaveBeenCalled();
    expect(look.isLooking()).toBe(false);
  });

  it('is refused while a project opens', async () => {
    const { app, look } = setUp([missing('a.dem')], { isOpening: () => true });
    await look.lookAgain();
    expect(app.exists).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain('still opening');
  });

  it('asks and changes nothing while a capture batch runs', async () => {
    const a = missing('a.dem');
    const { app, projectDemos, look } = setUp([a], { moved: { [a.path]: 'E:/a.dem' }, isHeld: () => true });
    await look.lookAgain();
    expect(app.ask).not.toHaveBeenCalled();
    expect(projectDemos.relocateFound).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain('A capture batch is running');
  });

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

  it('a check that failed says so and leaves every row missing', async () => {
    const a = missing('a.dem');
    const { look } = setUp([a], { exists: vi.fn(async () => null) });
    await look.lookAgain();
    expect(a.missing).toBe(true);
    expect(toasts()[0]).toContain("Couldn't look");
    expect(look.isLooking()).toBe(false);
  });
});

describe('after a Locate that matched', () => {
  const located = { from: 'G:/cloud/z.dem', to: 'E:/new/z.dem' };

  it('offers the other missing demos found near it', async () => {
    const demos = ['a', 'b'].map((n) => missing(`${n}.dem`));
    const { app, projectDemos, look } = setUp(demos, { moved: { 'G:/cloud/a.dem': 'E:/new/a.dem' } });
    await look.offerOthers(located);
    expect(projectDemos.lookForMoved).toHaveBeenCalledWith(demos, { near: located });
    expect(app.ask.mock.calls[0][0]).toHaveLength(1);
    expect(app.ask.mock.calls[0][1]).toMatchObject({ cancelLabel: 'Only this one' });
    expect(demos[0].path).toBe('E:/new/a.dem');
    expect(demos[1].missing).toBe(true);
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
  });
});
