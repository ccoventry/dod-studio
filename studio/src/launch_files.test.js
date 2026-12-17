import { describe, it, expect, vi, afterEach } from 'vitest';
import { routeOpenedFiles, normalizeDemTarget, createLaunchFiles, showCaptureQueue } from './launch_files.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { demOpenWithNote } from './file_types_settings.js';
import { STRINGS } from './strings.js';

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

// The popup, answered by the test: `question.choose(choice)`.
function fakeQuestion(demos) {
  const shown = [...demos];
  let choose;
  const answer = new Promise((resolve) => { choose = resolve; });
  const question = { answer, add: (more) => shown.push(...more), list: () => [...shown], choose };
  fakeQuestion.last = question;
  return question;
}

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
    setDemTarget: vi.fn(),
    askDemo: vi.fn((demos) => fakeQuestion(demos)),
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

  it('sends one demo to the Demo Analyzer by default, without a question', async () => {
    const { app, launch } = harness({ files: [['D:\\demos\\a.dem']] });
    await launch.start();
    expect(app.askDemo).not.toHaveBeenCalled();
    expect(app.openDemoInAnalyzer).toHaveBeenCalledWith('D:\\demos\\a.dem');
    expect(app.showAnalyzerTab).toHaveBeenCalledTimes(1);
    expect(app.addDemosToQueue).not.toHaveBeenCalled();
    expect(app.showQueue).not.toHaveBeenCalled();
  });

  // The Demo Analyzer opens one demo (#2051, #1936): several ask which.
  describe('several demos and the Demo Analyzer', () => {
    const three = ['D:\\demos\\a.dem', 'D:\\demos\\b.dem', 'D:\\demos\\c.dem'];

    async function asked(files = [three]) {
      const h = harness({ files });
      const started = h.launch.start();
      await vi.waitFor(() => expect(h.app.askDemo).toHaveBeenCalled());
      return { ...h, started, question: fakeQuestion.last };
    }

    it('asks with every demo and opens nothing until answered', async () => {
      const { app, question, started } = await asked();
      expect(app.askDemo).toHaveBeenCalledWith(three);
      expect(app.openDemoInAnalyzer).not.toHaveBeenCalled();
      expect(app.addDemosToQueue).not.toHaveBeenCalled();
      expect(app.log).toHaveBeenCalledWith(expect.stringContaining('3 demos selected'));
      question.choose({ kind: 'cancel' });
      await started;
    });

    it('opening one picked demo shows just that one', async () => {
      const { app, question, started } = await asked();
      question.choose({ kind: 'pick', path: three[1] });
      await started;
      expect(app.openDemoInAnalyzer).toHaveBeenCalledTimes(1);
      expect(app.openDemoInAnalyzer).toHaveBeenCalledWith(three[1]);
      expect(app.showAnalyzerTab).toHaveBeenCalledTimes(1);
      expect(app.addDemosToQueue).not.toHaveBeenCalled();
      expect(app.setDemTarget).not.toHaveBeenCalled();
    });

    it('"open all in Studio" queues them all and makes Studio the setting', async () => {
      const { app, question, started } = await asked();
      question.choose({ kind: 'studio' });
      await started;
      expect(app.setDemTarget).toHaveBeenCalledWith('queue');
      expect(app.showQueue).toHaveBeenCalledTimes(1);
      expect(app.addDemosToQueue).toHaveBeenCalledWith(three);
      expect(app.openDemoInAnalyzer).not.toHaveBeenCalled();
      expect(app.log).toHaveBeenCalledWith(expect.stringContaining('now Studio'));
    });

    it('cancel opens none and leaves the setting alone', async () => {
      const { app, question, started } = await asked();
      question.choose({ kind: 'cancel' });
      await started;
      expect(app.openDemoInAnalyzer).not.toHaveBeenCalled();
      expect(app.addDemosToQueue).not.toHaveBeenCalled();
      expect(app.setDemTarget).not.toHaveBeenCalled();
      expect(app.showAnalyzerTab).not.toHaveBeenCalled();
      expect(app.toast).not.toHaveBeenCalled();
      expect(app.log).toHaveBeenCalledWith(expect.stringContaining('cancelled'));
    });

    it('demos that arrive while the question is open join its list, with no second question', async () => {
      const { app, question, started, launch } = await asked([three, ['D:\\demos\\d.dem']]);
      await launch.drain();
      expect(app.askDemo).toHaveBeenCalledTimes(1);
      expect(question.list()).toEqual([...three, 'D:\\demos\\d.dem']);
      question.choose({ kind: 'studio' });
      await started;
      expect(app.addDemosToQueue).toHaveBeenCalledWith([...three, 'D:\\demos\\d.dem']);
    });

    it('the Studio queue target never asks', async () => {
      const { app, launch } = harness({ files: [three], target: 'queue' });
      await launch.start();
      expect(app.askDemo).not.toHaveBeenCalled();
      expect(app.addDemosToQueue).toHaveBeenCalledWith(three);
      expect(app.setDemTarget).not.toHaveBeenCalled();
    });
  });

  it('a batch of two projects opens the first and names the second', async () => {
    const { app, launch } = harness({ files: [['D:\\p\\one.dodstudio', 'D:\\p\\two.dodstudio']] });
    await launch.start();
    expect(app.openProject).toHaveBeenCalledTimes(1);
    expect(app.openProject).toHaveBeenCalledWith('D:\\p\\one.dodstudio');
    expect(app.toast).toHaveBeenCalledWith(
      expect.stringMatching(/one\.dodstudio was opened and two\.dodstudio was not/), 'warning', expect.any(Number));
    expect(app.log).toHaveBeenCalledWith(expect.stringContaining('1 project(s)'));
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

// Several copies hand files over one after another, each with its own
// event; the backend's take returns whatever has arrived so far.
function liveHarness() {
  let handedOver = [];
  const app = {
    openProject: vi.fn(async () => true),
    openDemoInAnalyzer: vi.fn(async () => {}),
    addDemosToQueue: vi.fn(async () => true),
    getDemTarget: () => 'analyzer',
    toast: vi.fn(),
    log: vi.fn(),
    take: vi.fn(async () => { const files = handedOver; handedOver = []; return files; }),
    listenFor: vi.fn(async (event, cb) => { app.fire = cb; }),
    showQueue: vi.fn(),
    showAnalyzerTab: vi.fn(),
    setDemTarget: vi.fn(),
    askDemo: vi.fn((demos) => fakeQuestion(demos)),
  };
  const handOver = (files) => { handedOver.push(...files); app.fire(); };
  return { app, handOver, launch: createLaunchFiles(app) };
}

describe('a burst handed over by several copies (#2079 review round 2)', () => {
  afterEach(() => vi.useRealTimers());

  async function startedLongAgo(h) {
    await h.launch.start();
    await vi.advanceTimersByTimeAsync(10_000);
  }

  it('waits for a quiet spell, so two events close together are one batch of demos', async () => {
    vi.useFakeTimers();
    const h = liveHarness();
    await startedLongAgo(h);
    h.handOver(['D:\\demos\\a.dem']);
    await vi.advanceTimersByTimeAsync(50);
    h.handOver(['D:\\demos\\b.dem', 'D:\\demos\\c.dem']);
    await vi.advanceTimersByTimeAsync(1000);
    expect(h.app.askDemo).toHaveBeenCalledTimes(1);
    expect(h.app.askDemo).toHaveBeenCalledWith(['D:\\demos\\a.dem', 'D:\\demos\\b.dem', 'D:\\demos\\c.dem']);
    fakeQuestion.last.choose({ kind: 'cancel' });
  });

  it('two projects handed over close together open the first and name the second', async () => {
    vi.useFakeTimers();
    const h = liveHarness();
    await startedLongAgo(h);
    h.handOver(['D:\\p\\one.dodstudio']);
    await vi.advanceTimersByTimeAsync(50);
    h.handOver(['D:\\p\\two.dodstudio']);
    await vi.advanceTimersByTimeAsync(1000);
    expect(h.app.openProject).toHaveBeenCalledTimes(1);
    expect(h.app.openProject).toHaveBeenCalledWith('D:\\p\\one.dodstudio');
    expect(h.app.toast).toHaveBeenCalledWith(
      expect.stringMatching(/one\.dodstudio was opened and two\.dodstudio was not/), 'warning', expect.any(Number));
  });

  // A copy slower than the quiet spell still splits the burst: the demo the
  // first batch showed is named with the rest, and its project stays open.
  it('a batch split past the quiet spell asks about the demo the first showed too', async () => {
    vi.useFakeTimers();
    const h = liveHarness();
    await startedLongAgo(h);
    h.handOver(['D:\\demos\\a.dem']);
    await vi.advanceTimersByTimeAsync(500);
    h.handOver(['D:\\demos\\b.dem', 'D:\\demos\\c.dem']);
    await vi.advanceTimersByTimeAsync(1000);
    expect(h.app.askDemo).toHaveBeenCalledWith(['D:\\demos\\a.dem', 'D:\\demos\\b.dem', 'D:\\demos\\c.dem']);
    fakeQuestion.last.choose({ kind: 'cancel' });
  });

  it('a late copy of a cancelled burst is not asked about again', async () => {
    vi.useFakeTimers();
    const h = liveHarness();
    await startedLongAgo(h);
    h.handOver(['a.dem', 'b.dem']);
    await vi.advanceTimersByTimeAsync(400);
    fakeQuestion.last.choose({ kind: 'cancel' });
    await vi.advanceTimersByTimeAsync(100);
    h.handOver(['c.dem', 'd.dem']);
    await vi.advanceTimersByTimeAsync(1000);
    expect(h.app.askDemo).toHaveBeenCalledTimes(1);
    expect(h.app.openDemoInAnalyzer).not.toHaveBeenCalled();
  });

  it('a batch split past the quiet spell does not replace the project the first opened', async () => {
    vi.useFakeTimers();
    const h = liveHarness();
    await startedLongAgo(h);
    h.handOver(['D:\\p\\one.dodstudio']);
    await vi.advanceTimersByTimeAsync(500);
    h.handOver(['D:\\p\\two.dodstudio']);
    await vi.advanceTimersByTimeAsync(1000);
    expect(h.app.openProject).toHaveBeenCalledTimes(1);
    expect(h.app.toast).toHaveBeenCalledWith(
      expect.stringMatching(/one\.dodstudio was opened and two\.dodstudio was not/), 'warning', expect.any(Number));
  });

  it('a double-click well after the last batch opens as usual', async () => {
    vi.useFakeTimers();
    const h = liveHarness();
    await startedLongAgo(h);
    h.handOver(['D:\\p\\one.dodstudio']);
    await vi.advanceTimersByTimeAsync(10_000);
    h.handOver(['D:\\p\\two.dodstudio']);
    await vi.advanceTimersByTimeAsync(1000);
    expect(h.app.openProject).toHaveBeenLastCalledWith('D:\\p\\two.dodstudio');
    expect(h.app.toast).not.toHaveBeenCalled();
  });
});

describe('what the toast says was opened, was (#2079 review round 2)', () => {
  it('names every project when openProject says it did not open', async () => {
    const { app, launch } = harness({ files: [['D:\\p\\one.dodstudio', 'D:\\p\\two.dodstudio']] });
    app.openProject.mockResolvedValueOnce(false);
    await launch.start();
    expect(app.toast).toHaveBeenCalledTimes(1);
    const [text] = app.toast.mock.calls[0];
    expect(text).toContain('one.dodstudio, two.dodstudio were not opened');
    expect(text).not.toContain('was opened');
    expect(app.log).toHaveBeenCalledWith(expect.stringContaining('2 project(s)'));
  });

});

describe('toast grammar (#2079 review round 2)', () => {
  it('says "was not" for one name and "were not" for several', () => {
    const S = STRINGS.OPENED_FILES;
    expect(S.projectsNotOpenedToast('one', ['two', 'three'])).toContain('two, three were not');
    expect(S.noProjectOpenedToast(['one'])).toBe('one was not opened.');
  });

  it("the scan-running toast agrees with how many demos it names", () => {
    const toastFor = STRINGS.DROP.openedWhileScanningToast;
    expect(toastFor(['a.dem'])).toContain('a.dem was not added. Open it again');
    expect(toastFor(['a.dem', 'b.dem'])).toContain('a.dem, b.dem were not added. Open them again');
    expect(toastFor(['a', 'b', 'c', 'd', 'e'])).toContain('a, b, c and 2 more were not added');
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
