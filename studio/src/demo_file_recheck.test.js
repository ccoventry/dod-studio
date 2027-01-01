import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { createDemoFileRecheck } = await import('./demo_file_recheck.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');

const demo = (name) => ({ name, path: `C:/demos/${name}` });

// The queue, a disk holding `onDisk`, and project_demos.js's two markers as
// small stand-ins: a gone file is found again under `renamed[path]`.
function setUp(demos, { onDisk = demos.map((d) => d.path), renamed = {} } = {}) {
  const disk = new Set(onDisk);
  const target = new EventTarget();
  let clock = 0;
  const app = {
    getDemos: () => demos,
    markDemosGone: vi.fn(async (gone) => gone.map((d) => Object.assign(d, { missing: true, foundAt: renamed[d.path] || null }))),
    markDemosBack: vi.fn((back) => back.forEach((d) => Object.assign(d, { missing: false, foundAt: null }))),
    refreshQueue: vi.fn(),
    useFoundCopies: vi.fn(),
    exists: vi.fn(async (paths) => paths.map((p) => disk.has(p))),
    now: () => clock,
    target,
    onReturned: vi.fn(),
    isLookRunning: vi.fn(() => false),
    isLookingFor: vi.fn(() => false),
    progress: { begin: vi.fn(() => 'job'), end: vi.fn() },
  };
  const recheck = createDemoFileRecheck(app);
  const focus = async () => {
    target.dispatchEvent(new Event('focus'));
    // Let the look's promises settle.
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
  };
  return { app, recheck, disk, focus, target, advance: (ms) => { clock += ms; } };
}

beforeEach(() => vi.clearAllMocks());

describe('the look on focus', () => {
  it('marks a demo whose file went missing, redraws the queue and logs it once', async () => {
    const [a, b] = [demo('a.dem'), demo('b.dem')];
    const { app, disk, focus } = setUp([a, b]);
    disk.delete(b.path);
    await focus();
    expect(app.markDemosGone).toHaveBeenCalledWith([b]);
    expect(b.missing).toBe(true);
    expect(app.refreshQueue).toHaveBeenCalledWith(false);
    expect(logFrontendEvent).toHaveBeenCalledTimes(1);
    expect(logFrontendEvent.mock.calls[0][0]).toContain('1 gone (b.dem)');
  });

  it('names a renamed file that was found and offers Use found copy', async () => {
    const a = demo('a.dem');
    const { app, disk, focus } = setUp([a], { renamed: { 'C:/demos/a.dem': 'C:/demos/ax.dem' } });
    disk.delete(a.path);
    await focus();
    const [message, type, , { action }] = showToast.mock.calls[0];
    expect(message).toContain('No longer where the queue says: a.dem');
    expect(message).toContain('Use found copy');
    expect(type).toBe('warning');
    action.onClick();
    expect(app.useFoundCopies).toHaveBeenCalledWith([a]);
  });

  it('clears a missing demo whose file is back, and says so', async () => {
    const a = Object.assign(demo('a.dem'), { missing: true, foundAt: null });
    const { app, focus } = setUp([a]);
    await focus();
    expect(app.markDemosBack).toHaveBeenCalledWith([a]);
    expect(a.missing).toBe(false);
    expect(showToast.mock.calls.map((c) => c[0])).toEqual(['1 demo is back.']);
    expect(app.onReturned).toHaveBeenCalledTimes(1);
    expect(logFrontendEvent.mock.calls[0][0]).toContain('1 back (a.dem)');
  });

  it('counts those still missing, and repeats nothing on the next focus', async () => {
    const [a, b] = ['a.dem', 'b.dem'].map((n) => Object.assign(demo(n), { missing: true, foundAt: null }));
    const { focus, advance } = setUp([a, b], { onDisk: [a.path] });
    await focus();
    expect(showToast.mock.calls.map((c) => c[0])).toEqual(['1 demo is back, 1 still missing.']);
    advance(5000);
    await focus();
    expect(showToast).toHaveBeenCalledTimes(1);
  });

  it('leaves telling what came of its own demos to a Look again that started meanwhile', async () => {
    const [a, b] = ['a.dem', 'b.dem'].map((n) => Object.assign(demo(n), { missing: true, foundAt: null }));
    const { app, recheck, focus } = setUp([a, b]);
    let answer;
    app.exists.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    await focus();
    app.isLookingFor.mockImplementation((d) => d === a);
    answer([true, true]);
    await recheck.focusLookDone();
    expect([a.missing, b.missing]).toEqual([false, false]);
    expect(showToast.mock.calls.map((c) => c[0])).toEqual(['1 demo is back.']);
  });

  it('focusLookDone waits for the look under way', async () => {
    const { app, recheck, focus } = setUp([demo('a.dem')]);
    let answer;
    app.exists.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    await focus();
    let done = false;
    const wait = recheck.focusLookDone().then(() => { done = true; });
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    expect(done).toBe(false);
    answer([true]);
    await wait;
  });

  it('draws nothing between the press and the release of the click that gave the focus', async () => {
    const a = Object.assign(demo('a.dem'), { missing: true, foundAt: null });
    const { app, recheck, focus, target } = setUp([a]);
    target.dispatchEvent(new Event('pointerdown'));
    await focus();
    expect(app.refreshQueue).not.toHaveBeenCalled();
    target.dispatchEvent(new Event('pointerup'));
    expect(app.refreshQueue).not.toHaveBeenCalled(); // the click comes first
    await recheck.focusLookDone();
    expect(app.refreshQueue).toHaveBeenCalledTimes(1);
  });

  it('does not look on focus while a Look again runs', async () => {
    const { app, focus } = setUp([demo('a.dem')]);
    app.isLookRunning.mockReturnValue(true);
    await focus();
    expect(app.exists).not.toHaveBeenCalled();
  });

  it('another project opened during the look: its answer marks and names nothing', async () => {
    const demos = [Object.assign(demo('a.dem'), { missing: true }), demo('b.dem')];
    const { app, recheck, focus } = setUp(demos);
    let answer;
    app.exists.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    await focus();
    const [a, b] = demos;
    demos.splice(0, 2, demo('other.dem'));
    answer([true, false]);
    await recheck.focusLookDone();
    expect(a.missing).toBe(true);
    expect(b.missing).toBeUndefined();
    expect(app.markDemosGone).not.toHaveBeenCalled();
    expect(showToast).not.toHaveBeenCalled();
  });

  it('logs nothing and redraws nothing when every file is where it was', async () => {
    const { app, focus } = setUp([demo('a.dem')]);
    await focus();
    expect(app.exists).toHaveBeenCalledTimes(1);
    expect(app.refreshQueue).not.toHaveBeenCalled();
    expect(logFrontendEvent).not.toHaveBeenCalled();
  });

  it('a focus soon after the last one does not look again', async () => {
    const { app, focus, advance } = setUp([demo('a.dem')]);
    await focus();
    advance(500);
    await focus();
    expect(app.exists).toHaveBeenCalledTimes(1);
    advance(5000);
    await focus();
    expect(app.exists).toHaveBeenCalledTimes(2);
  });

  it('a failed look leaves every row as it was', async () => {
    const a = demo('a.dem');
    const { app, focus } = setUp([a]);
    app.exists.mockResolvedValueOnce(null);
    await focus();
    expect(app.markDemosGone).not.toHaveBeenCalled();
    expect(a.missing).toBeUndefined();
  });

  it('says nothing when project_demos.js marked none (its own missing check has them)', async () => {
    const a = demo('a.dem');
    const { app, disk, focus } = setUp([a]);
    app.markDemosGone.mockResolvedValueOnce([]);
    disk.delete(a.path);
    await focus();
    expect(app.markDemosGone).toHaveBeenCalledWith([a]);
    expect(app.refreshQueue).not.toHaveBeenCalled();
    expect(logFrontendEvent).not.toHaveBeenCalled();
    expect(showToast).not.toHaveBeenCalled();
  });
});

describe('ensurePresent', () => {
  it('a file that is back: the row is cleared with no toast, since the action goes on', async () => {
    const a = Object.assign(demo('a.dem'), { missing: true, foundAt: null });
    const { app, recheck } = setUp([a]);
    expect(await recheck.ensurePresent([a])).toBe(true);
    expect(a.missing).toBe(false);
    expect(app.onReturned).toHaveBeenCalledWith([a]);
    expect(showToast).not.toHaveBeenCalled();
  });

  it.each([['ensurePresent'], ['lookMissing']])('%s shows what it waits for when a drive is slow to answer', async (action) => {
    vi.useFakeTimers();
    try {
      const a = demo('a.dem');
      const { app, recheck } = setUp([a]);
      let answer;
      app.exists.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
      const done = recheck[action]([a]);
      await vi.advanceTimersByTimeAsync(300);
      expect(app.progress.begin).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(300);
      expect(app.progress.begin).toHaveBeenCalledWith({ text: "Checking that the demo's file is there…" });
      answer([true]);
      await done;
      expect(app.progress.end).toHaveBeenCalledWith('job');
      await recheck[action]([a]); // a quick one shows nothing
      await vi.advanceTimersByTimeAsync(1000);
      expect(app.progress.begin).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('resolves true when the file is there, with no toast', async () => {
    const a = demo('a.dem');
    const { recheck } = setUp([a]);
    expect(await recheck.ensurePresent([a])).toBe(true);
    expect(showToast).not.toHaveBeenCalled();
  });

  it('a file gone since the last look: marked, one error toast naming it and Locate, resolves false', async () => {
    const a = demo('a.dem');
    const { app, recheck, disk } = setUp([a]);
    disk.delete(a.path);
    expect(await recheck.ensurePresent([a])).toBe(false);
    expect(app.markDemosGone).toHaveBeenCalledWith([a]);
    expect(showToast).toHaveBeenCalledTimes(1);
    const [message, type] = showToast.mock.calls[0];
    expect(type).toBe('error');
    expect(message).toContain('Not found: a.dem');
    expect(message).toContain('Locate');
  });

  it('a demo already marked missing and still gone is refused too', async () => {
    const a = Object.assign(demo('a.dem'), { missing: true, foundAt: 'C:/demos/ax.dem' });
    const { recheck } = setUp([a], { onDisk: [] });
    expect(await recheck.ensurePresent([a])).toBe(false);
    expect(showToast.mock.calls[0][0]).toContain('Use found copy');
  });

  it('a check that failed lets the action run', async () => {
    const a = demo('a.dem');
    const { app, recheck } = setUp([a]);
    app.exists.mockResolvedValueOnce(null);
    expect(await recheck.ensurePresent([a])).toBe(true);
  });
});
