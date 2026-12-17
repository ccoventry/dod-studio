import { describe, it, expect, vi } from 'vitest';
import { routeOpenedFiles, normalizeDemTarget, createLaunchFiles, showCaptureQueue } from './launch_files.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { demOpenWithNote } from './file_types_settings.js';

vi.mock('./nav.js', () => ({ switchNavTab: vi.fn(), setCaptureDetailSubtab: vi.fn() }));

// Files opened from Explorer (#528): a project opens like Load Project, a
// demo goes where Settings → Open .dem Files In says.

describe('routeOpenedFiles', () => {
  it('opens the first project, lists the others, and keeps every demo', () => {
    expect(routeOpenedFiles([
      'D:\\demos\\a.dem', 'D:\\p\\one.dodstudio', 'D:\\p\\two.json', 'D:\\demos\\b.dem', 'D:\\notes.txt',
    ])).toEqual({
      project: 'D:\\p\\one.dodstudio',
      otherProjects: ['D:\\p\\two.json'],
      demos: ['D:\\demos\\a.dem', 'D:\\demos\\b.dem'],
    });
  });

  it('opens nothing for nothing', () => {
    expect(routeOpenedFiles([])).toEqual({ project: null, otherProjects: [], demos: [] });
    expect(routeOpenedFiles(undefined)).toEqual({ project: null, otherProjects: [], demos: [] });
  });
});

describe('normalizeDemTarget', () => {
  it('is the Demo Analyzer unless the queue was picked', () => {
    expect(normalizeDemTarget('queue')).toBe('queue');
    expect(normalizeDemTarget('analyzer')).toBe('analyzer');
    expect(normalizeDemTarget(undefined)).toBe('analyzer');
    expect(normalizeDemTarget('something new')).toBe('analyzer');
  });
});

function harness({ files, target = 'analyzer', scanning = false }) {
  const batches = [...files];
  const app = {
    openProject: vi.fn(async () => true),
    openDemoInAnalyzer: vi.fn(async () => {}),
    addDemosToQueue: vi.fn(async () => true),
    getDemTarget: () => target,
    isScanning: () => scanning,
    toast: vi.fn(),
    log: vi.fn(),
    take: vi.fn(async () => batches.shift() || []),
    listenFor: vi.fn(async (event, cb) => { app.fire = cb; }),
    showQueue: vi.fn(),
    showAnalyzerTab: vi.fn(),
  };
  return { app, launch: createLaunchFiles(app) };
}

describe('createLaunchFiles', () => {
  it('opens a double-clicked project the same way as Load Project', async () => {
    const { app, launch } = harness({ files: [['D:\\p\\WSOD25.dodstudio']] });
    await launch.start();
    expect(app.openProject).toHaveBeenCalledWith('D:\\p\\WSOD25.dodstudio');
    expect(app.openDemoInAnalyzer).not.toHaveBeenCalled();
    expect(app.addDemosToQueue).not.toHaveBeenCalled();
  });

  it('sends a demo to the Demo Analyzer by default', async () => {
    const { app, launch } = harness({ files: [['D:\\demos\\a.dem', 'D:\\demos\\b.dem']] });
    await launch.start();
    expect(app.openDemoInAnalyzer).toHaveBeenCalledTimes(1);
    expect(app.openDemoInAnalyzer).toHaveBeenCalledWith('D:\\demos\\b.dem');
    expect(app.showAnalyzerTab).toHaveBeenCalledTimes(1);
    expect(app.addDemosToQueue).not.toHaveBeenCalled();
    expect(app.showQueue).not.toHaveBeenCalled();
  });

  // A batch never leaves a file out without saying so (#2079's review).
  it('names the demos the Demo Analyzer did not open, and logs how many', async () => {
    const { app, launch } = harness({ files: [['D:\\demos\\a.dem', 'D:\\demos\\b.dem', 'D:\\demos\\c.dem']] });
    await launch.start();
    expect(app.openDemoInAnalyzer).toHaveBeenCalledWith('D:\\demos\\c.dem');
    expect(app.toast).toHaveBeenCalledTimes(1);
    const [text, kind] = app.toast.mock.calls[0];
    expect(text).toContain('c.dem was opened');
    expect(text).toContain('a.dem, b.dem was not');
    expect(kind).toBe('warning');
    expect(app.log).toHaveBeenCalledWith(expect.stringContaining('0 project(s) and 2 demo(s)'));
  });

  it('a batch of two projects opens the first and names the second', async () => {
    const { app, launch } = harness({ files: [['D:\\p\\one.dodstudio', 'D:\\p\\two.dodstudio']] });
    await launch.start();
    expect(app.openProject).toHaveBeenCalledTimes(1);
    expect(app.openProject).toHaveBeenCalledWith('D:\\p\\one.dodstudio');
    expect(app.toast).toHaveBeenCalledWith(
      expect.stringMatching(/one\.dodstudio was opened and two\.dodstudio was not/), 'warning', expect.any(Number));
    expect(app.log).toHaveBeenCalledWith(expect.stringContaining('1 project(s) and 0 demo(s)'));
  });

  it('says nothing when every file was opened', async () => {
    const { app, launch } = harness({ files: [['D:\\p\\one.dodstudio', 'D:\\demos\\a.dem']] });
    await launch.start();
    expect(app.toast).not.toHaveBeenCalled();
    expect(app.log).not.toHaveBeenCalled();
  });

  it("adds demos to Studio's queue when Settings says so", async () => {
    const { app, launch } = harness({ files: [['D:\\demos\\a.dem', 'D:\\demos\\b.dem']], target: 'queue' });
    await launch.start();
    expect(app.addDemosToQueue).toHaveBeenCalledWith(['D:\\demos\\a.dem', 'D:\\demos\\b.dem']);
    expect(app.openDemoInAnalyzer).not.toHaveBeenCalled();
    expect(app.showAnalyzerTab).not.toHaveBeenCalled();
  });

  // Studio reopens on its last sub-tab, and Render or Configuration has no
  // queue to watch the demos arrive in.
  it('shows the queue before adding to it', async () => {
    const { app, launch } = harness({ files: [['D:\\demos\\a.dem']], target: 'queue' });
    await launch.start();
    expect(app.showQueue).toHaveBeenCalledTimes(1);
    expect(app.showQueue.mock.invocationCallOrder[0]).toBeLessThan(app.addDemosToQueue.mock.invocationCallOrder[0]);
  });

  it("the queue is Studio's Highlights sub-tab, whichever sub-tab was open", () => {
    showCaptureQueue();
    expect(switchNavTab).toHaveBeenCalledWith('workspace');
    expect(setCaptureDetailSubtab).toHaveBeenCalledWith('highlights');
  });

  // A second scan beside a running one is what a drop refuses too (#530,
  // demo_drop.js): the queue would take both scans' results at once.
  it('a demo opened while a queue scan runs is not scanned beside it, and says so', async () => {
    const { app, launch } = harness({ files: [['D:\\demos\\a.dem']], target: 'queue', scanning: true });
    await launch.start();
    expect(app.addDemosToQueue).not.toHaveBeenCalled();
    expect(app.toast).toHaveBeenCalledWith(expect.stringContaining('a.dem'), 'warning', expect.any(Number));
  });

  it('a later double-click is opened when the backend says it arrived', async () => {
    const { app, launch } = harness({ files: [[], ['D:\\p\\second.dodstudio']] });
    await launch.start();
    expect(app.listenFor).toHaveBeenCalledWith('open_files_pending', expect.any(Function));
    expect(app.openProject).not.toHaveBeenCalled();
    await app.fire();
    expect(app.openProject).toHaveBeenCalledWith('D:\\p\\second.dodstudio');
  });

  it('a second batch waits for the first (its unsaved-changes prompt) to finish', async () => {
    let finishFirst;
    const { app, launch } = harness({ files: [['D:\\p\\one.dodstudio'], ['D:\\p\\two.dodstudio']] });
    app.openProject.mockImplementationOnce(() => new Promise((resolve) => { finishFirst = resolve; }));
    const first = launch.start();
    await vi.waitFor(() => expect(app.openProject).toHaveBeenCalledTimes(1));
    const second = launch.drain();
    await Promise.resolve();
    expect(app.openProject).toHaveBeenCalledTimes(1);
    finishFirst(true);
    await first;
    await second;
    expect(app.openProject).toHaveBeenLastCalledWith('D:\\p\\two.dodstudio');
  });

  it('one failure does not stop later files', async () => {
    const { app, launch } = harness({ files: [['D:\\p\\bad.dodstudio'], ['D:\\p\\good.dodstudio']] });
    app.openProject.mockRejectedValueOnce(new Error('boom'));
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    await launch.start();
    await launch.drain();
    expect(app.openProject).toHaveBeenLastCalledWith('D:\\p\\good.dodstudio');
    error.mockRestore();
  });
});

describe('demOpenWithNote', () => {
  it('says nothing unless Open With opens another copy', () => {
    expect(demOpenWithNote(null)).toBe('');
    expect(demOpenWithNote({ registered: false, thisCopy: false, otherExe: null })).toBe('');
    expect(demOpenWithNote({ registered: true, thisCopy: true, otherExe: null })).toBe('');
    expect(demOpenWithNote({ registered: true, thisCopy: false, otherExe: 'D:\\dev\\dod-studio.exe' }))
      .toContain('D:\\dev\\dod-studio.exe');
  });
});
