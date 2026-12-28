import { describe, it, expect, vi } from 'vitest';
import { recordRender, rendersOf, projectRenderedVideos } from './take_renders.js';
import { createClipRelink } from './clip_relink.js';

const KEY = 's/b0';
const render = (started) => ({
  started_unix_ms: started, stream: 'all', codec: 'prores', fps: 60, outcome: 'finished',
  output_path: `D:/exports/clip_${started}.mov`,
});

function setUp({ report, relinkError = null, folder = 'E:/sorted' } = {}) {
  const index = { [KEY]: ['uid'] };
  recordRender(index, KEY, render(1));
  recordRender(index, KEY, render(2));
  let current = index;
  let progressHandler = null;
  const unlisten = vi.fn();
  const io = {
    listen: vi.fn((name, fn) => { progressHandler = fn; return Promise.resolve(unlisten); }),
    relink: vi.fn(async () => {
      progressHandler?.({ payload: { step: 'checking', done: 0, total: 3 } });
      if (relinkError) throw relinkError;
      return report;
    }),
    pickFolder: vi.fn(async () => folder),
    cancel: vi.fn(async () => {}),
    log: vi.fn(),
    toast: vi.fn(),
    ask: vi.fn(async () => []),
    isDialogOpen: vi.fn(() => false),
    wait: vi.fn(async () => {}),
    progress: { show: vi.fn(), hide: vi.fn() },
  };
  const markDirty = vi.fn();
  const onBusy = vi.fn();
  const relink = createClipRelink({ getTakeIndex: () => current, markDirty, onBusy, io });
  return { index, io, markDirty, onBusy, unlisten, relink, swap: (next) => { current = next; } };
}

const ALL_FOUND = {
  clips: [
    { path: 'D:/exports/clip_1.mov', found_by: 'in_place', size_bytes: 1, content_hash: 'aa' },
    { path: 'E:/sorted/renamed.mov', found_by: 'file_tag', size_bytes: 2, content_hash: 'bb' },
  ],
  search_complete: true,
};

describe('Find Moved Videos', () => {
  it('points the project at a moved video, marks it unsaved and logs the counts', async () => {
    const { index, io, markDirty, unlisten, relink } = setUp({ report: ALL_FOUND });
    expect(await relink.run()).toEqual({ moved: 1, notFound: 0, superseded: 0, changed: 2 });
    expect(io.relink).toHaveBeenCalledWith([
      expect.objectContaining({ take_key: KEY, started_unix_ms: 1, stream: 'all' }),
      expect.objectContaining({ take_key: KEY, started_unix_ms: 2, output_path: 'D:/exports/clip_2.mov' }),
    ], null);
    expect(rendersOf(index, KEY)[1].output_path).toBe('E:/sorted/renamed.mov');
    expect(markDirty).toHaveBeenCalledTimes(1);
    expect(io.log.mock.calls[0][0]).toContain('1 of 2 videos found in a new place');
    expect(io.toast.mock.calls[0]).toEqual(['Found 1 moved video and pointed the project at it.', 'success']);
    expect(unlisten).toHaveBeenCalled();
  });

  it('shows progress from the first moment to the end, and greys the button out meanwhile', async () => {
    const { io, onBusy, relink } = setUp({ report: ALL_FOUND });
    await relink.run();
    expect(io.progress.show.mock.calls[0][0].text).toBe('Looking at video 1 of 2 where it was rendered…');
    expect(io.progress.show.mock.calls[1][0].text).toBe('Reading the tag of file 1 of 3…');
    expect(io.progress.hide).toHaveBeenCalledTimes(1);
    expect(onBusy.mock.calls).toEqual([[true], [false]]);
  });

  it('offers a folder when videos are still not found, and looks there', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink } = setUp({ report });
    await relink.run();
    const [text, kind, , options] = io.toast.mock.calls[0];
    expect(text).toBe('No moved videos found. 1 of 2 still not found.');
    expect(kind).toBe('info');
    expect(options.actions.map((a) => a.label)).toEqual(['Show them…', 'Look in a folder…']);
    // The list is reached only from here: the toast stays until closed.
    expect(options.sticky).toBe(true);
    await relink.pickAndRun();
    expect(io.pickFolder).toHaveBeenCalled();
    expect(io.relink).toHaveBeenLastCalledWith(expect.any(Array), 'E:/sorted');
  });

  it('lists the videos still not found, none ticked, with where each was last (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, markDirty, relink } = setUp({ report });
    await relink.run();
    markDirty.mockClear();
    const show = io.toast.mock.calls[0][3].actions[0];
    expect(await show.onClick()).toBe(0);
    const [entries, options] = io.ask.mock.calls[0];
    expect(entries).toEqual([{ primary: 'clip_2.mov', secondary: 'last in D:/exports', title: 'D:/exports/clip_2.mov' }]);
    expect(options).toMatchObject({ title: 'Videos still not found', cancelLabel: 'Close', tickedAtStart: false });
    expect(options.message).toContain('it was last on D:.');
    expect(options.useLabel(1, 1)).toBe('Forget it');
    expect(markDirty).not.toHaveBeenCalled();
    expect(io.log).toHaveBeenLastCalledWith('[clip-relink] still-not-found list closed: forgot 0 of 1 video');
  });

  it("gives the focus back to Find Moved Videos, since the toast's button that opened the list is gone (#2420)", async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink } = setUp({ report });
    await relink.run();
    await io.toast.mock.calls[0][3].actions[0].onClick();
    const findButton = { id: 'find-moved-videos-btn' };
    const openTab = { className: 'nav-tab-btn active' };
    const saved = globalThis.document;
    globalThis.document = {
      querySelector: (sel) => ({ '#find-moved-videos-btn': findButton, '.nav-tab-btn.active': openTab })[sel] ?? null,
    };
    try {
      // The first one on screen gets it: away from the Render tab, the open tab's button.
      expect(io.ask.mock.calls[0][1].returnTo()).toEqual([findButton, openTab]);
    } finally {
      globalThis.document = saved;
    }
  });

  it('forgets the ticked ones: unsaved, said, and the next scan no longer looks for them (#1866)', async () => {
    const report = { clips: [{ path: null, found_by: 'missing' }, { path: null, found_by: 'missing' }], search_complete: true };
    const { index, io, markDirty, relink } = setUp({ report });
    await relink.run();
    io.ask.mockResolvedValueOnce([1]);
    expect(await io.toast.mock.calls[0][3].actions[0].onClick()).toBe(1);
    expect(markDirty).toHaveBeenCalledTimes(1);
    const [forgotText, forgotKind, , forgotOptions] = io.toast.mock.calls.at(-1);
    expect(forgotText).toBe('Forgot 1 video: Find Moved Videos, Export Project to VEGAS and Export VEGAS Relink List… leave it out. Save the project to keep this.');
    expect(forgotKind).toBe('success');
    expect(forgotOptions.action.label).toBe('Undo');
    expect(rendersOf(index, KEY)).toHaveLength(2);
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([1]);
    io.relink.mockResolvedValueOnce({ clips: [{ path: null, found_by: 'missing' }], search_complete: true });
    await relink.run();
    expect(io.relink.mock.calls[1][0].map((c) => c.started_unix_ms)).toEqual([1]);
    expect(io.toast.mock.calls.at(-1)[0]).toBe('No moved videos found. 1 of 1 still not found.');
  });

  it('the forget toast\'s Undo lists the videos again and marks the project unsaved again (#1866)', async () => {
    const report = { clips: [{ path: null, found_by: 'missing' }, { path: null, found_by: 'missing' }], search_complete: true };
    const { index, io, markDirty, relink } = setUp({ report });
    await relink.run();
    io.ask.mockResolvedValueOnce([0, 1]);
    expect(await io.toast.mock.calls[0][3].actions[0].onClick()).toBe(2);
    expect(projectRenderedVideos(index)).toEqual([]);
    io.toast.mock.calls.at(-1)[3].action.onClick();
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([1, 2]);
    expect(markDirty).toHaveBeenCalledTimes(2);
    expect(io.toast.mock.calls.at(-1)).toEqual(['Undone: Find Moved Videos, Export Project to VEGAS and Export VEGAS Relink List… count those 2 videos again.', 'success']);
    expect(io.log).toHaveBeenLastCalledWith('[clip-relink] forget undone: 2 videos listed again');
  });

  it('Undo changes nothing once another project is open, and says so (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { index, io, markDirty, relink, swap } = setUp({ report });
    await relink.run();
    io.ask.mockResolvedValueOnce([0]);
    await io.toast.mock.calls[0][3].actions[0].onClick();
    swap({});
    markDirty.mockClear();
    io.toast.mock.calls.at(-1)[3].action.onClick();
    expect(projectRenderedVideos(index).map((v) => v.started_unix_ms)).toEqual([1]);
    expect(markDirty).not.toHaveBeenCalled();
    expect(io.toast.mock.calls.at(-1)).toEqual(['Nothing was undone: that was for a project that is no longer open.', 'info']);
  });

  it('Show them… lists nothing once another project is open, and says so (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink, swap } = setUp({ report });
    await relink.run();
    swap({});
    expect(await io.toast.mock.calls[0][3].actions[0].onClick()).toBe(0);
    expect(io.ask).not.toHaveBeenCalled();
    expect(io.toast.mock.calls.at(-1)).toEqual(['That list was for a project that is no longer open. Use Find Moved Videos again for this one.', 'info']);
  });

  it('a scan with nothing left to look for takes the older result down too (#2273)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink, swap } = setUp({ report });
    const older = { remove: vi.fn() };
    io.toast.mockReturnValueOnce(older);
    await relink.run();
    swap({});
    await relink.run();
    expect(older.remove).toHaveBeenCalledTimes(1);
    expect(io.relink).toHaveBeenCalledTimes(1);
  });

  it('an older result\'s Show them… lists nothing once Find Moved Videos ran again (#1866)', async () => {
    const report = { clips: [{ path: null, found_by: 'missing' }, { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink } = setUp({ report });
    await relink.run();
    const firstShow = io.toast.mock.calls[0][3].actions[0];
    io.relink.mockResolvedValueOnce(ALL_FOUND);
    await relink.run();
    expect(await firstShow.onClick()).toBe(0);
    expect(io.ask).not.toHaveBeenCalled();
    expect(io.toast.mock.calls.at(-1)).toEqual(['That list is out of date: Find Moved Videos ran again since. Use the newest result.', 'info']);
  });

  it('Show them… lists nothing while another scan runs (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink } = setUp({ report });
    await relink.run();
    const firstShow = io.toast.mock.calls[0][3].actions[0];
    let finish;
    io.relink.mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
    const second = relink.run();
    await vi.waitFor(() => expect(finish).toBeTypeOf('function'));
    expect(await firstShow.onClick()).toBe(0);
    expect(io.ask).not.toHaveBeenCalled();
    expect(io.toast.mock.calls.at(-1)[0]).toBe('Find Moved Videos is still looking. When it is done, its result offers the list.');
    finish(ALL_FOUND);
    await second;
  });

  it('waits for another open dialog to close before it lists them, so it doesn\'t answer that one (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink } = setUp({ report });
    await relink.run();
    io.isDialogOpen.mockReturnValueOnce(true).mockReturnValueOnce(true);
    io.wait.mockImplementation(async () => { expect(io.ask).not.toHaveBeenCalled(); });
    await io.toast.mock.calls[0][3].actions[0].onClick();
    expect(io.wait).toHaveBeenCalledTimes(2);
    expect(io.ask).toHaveBeenCalledTimes(1);
  });

  it('lists nothing when another project opens while it waits for a dialog (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink, swap } = setUp({ report });
    await relink.run();
    io.isDialogOpen.mockReturnValue(true);
    io.wait.mockImplementationOnce(async () => { swap({}); });
    expect(await io.toast.mock.calls[0][3].actions[0].onClick()).toBe(0);
    expect(io.ask).not.toHaveBeenCalled();
    expect(io.toast.mock.calls.at(-1)[0]).toBe('That list was for a project that is no longer open. Use Find Moved Videos again for this one.');
  });

  it('takes the last result toast down when the next scan starts', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { io, relink } = setUp({ report });
    const shown = { remove: vi.fn() };
    io.toast.mockReturnValueOnce(shown);
    await relink.run();
    expect(shown.remove).not.toHaveBeenCalled();
    await relink.run();
    expect(shown.remove).toHaveBeenCalledTimes(1);
  });

  it('forgets nothing when another project opened while the list was up (#1866)', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const { index, io, markDirty, relink, swap } = setUp({ report });
    await relink.run();
    markDirty.mockClear();
    io.ask.mockImplementationOnce(async () => { swap({}); return [0]; });
    expect(await io.toast.mock.calls[0][3].actions[0].onClick()).toBe(0);
    expect(markDirty).not.toHaveBeenCalled();
    expect(projectRenderedVideos(index)).toHaveLength(2);
  });

  it('leaves the advice about files in the cloud up long enough to read', async () => {
    const report = { clips: [ALL_FOUND.clips[0], { path: null, found_by: 'missing' }], search_complete: true };
    const short = setUp({ report });
    await short.relink.run();
    const long = setUp({ report: { ...report, cloud_files_skipped: 3 } });
    await long.relink.run();
    expect(long.io.toast.mock.calls[0][0]).toContain('copy it to a disk on this PC or move it back, then use Find Moved Videos again (Look in a folder… if it is not in a render export folder).');
    expect(short.io.toast.mock.calls[0][2]).toBe(10000);
    expect(long.io.toast.mock.calls[0][2]).toBeGreaterThan(14000);
  });

  it('a cancelled folder dialog runs nothing', async () => {
    const { io, relink } = setUp({ report: ALL_FOUND, folder: null });
    expect(await relink.pickAndRun()).toBeNull();
    expect(io.relink).not.toHaveBeenCalled();
  });

  it('a project with no renders says so and asks the backend nothing', async () => {
    const { io, relink, swap } = setUp({ report: ALL_FOUND });
    swap({ other: ['x'] });
    expect(await relink.run()).toBeNull();
    expect(io.relink).not.toHaveBeenCalled();
    expect(io.toast.mock.calls[0][1]).toBe('info');
  });

  it('a failed scan says why and changes nothing', async () => {
    const { index, io, markDirty, relink } = setUp({ relinkError: 'Not searched: the folder E:/x wasn\'t found.' });
    expect(await relink.run()).toBeNull();
    expect(io.toast.mock.calls[0]).toEqual(["Couldn't look for the project's videos: Not searched: the folder E:/x wasn't found.", 'error']);
    expect(markDirty).not.toHaveBeenCalled();
    expect(rendersOf(index, KEY)[1].output_path).toBe('D:/exports/clip_2.mov');
    expect(io.progress.hide).toHaveBeenCalledTimes(1);
  });

  it('drops the answer when another project opened meanwhile', async () => {
    const { io, markDirty, relink, swap } = setUp({ report: ALL_FOUND });
    io.relink.mockImplementation(async () => { swap({}); return ALL_FOUND; });
    expect(await relink.run()).toBeNull();
    expect(markDirty).not.toHaveBeenCalled();
  });

  it('a second click while a scan runs starts nothing', async () => {
    const { io, relink } = setUp({ report: ALL_FOUND });
    const first = relink.run();
    expect(await relink.run()).toBeNull();
    await first;
    expect(io.relink).toHaveBeenCalledTimes(1);
  });

  it('Cancel asks the backend to stop only while a scan runs, and the toast says it stopped', async () => {
    const { io, relink } = setUp({ report: { ...ALL_FOUND, cancelled: true } });
    relink.cancel();
    expect(io.cancel).not.toHaveBeenCalled();
    io.relink.mockImplementation(async () => { relink.cancel(); return { ...ALL_FOUND, cancelled: true }; });
    await relink.run();
    expect(io.cancel).toHaveBeenCalledTimes(1);
    expect(io.toast.mock.calls[0]).toEqual(['Stopped. Found 1 moved video and pointed the project at it.', 'info']);
  });
});
