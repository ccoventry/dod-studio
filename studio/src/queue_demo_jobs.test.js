import { describe, it, expect, vi, beforeEach } from 'vitest';

// Removing a queued demo while its Split or Repair runs (#2137): the job
// would scan its pieces or repaired copy back into the queue when it ends.
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const {
  DEMO_JOB, beginDemoJob, beginDemoJobRun, busyRemoveText, demoJobOf, holdDemoJobsForRescan, isDemoJobRunning,
  isRepairJobRunning, refuseBusyDemos, refuseDemoJobDuringRescan, refuseDuringDemoJobs, renameDemoJobs, watchDemoJobs,
} = await import('./queue_demo_jobs.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

const demo = (name) => ({ path: `C:/demos/${name}`, name });

beforeEach(() => vi.clearAllMocks());

describe('which jobs run for a demo', () => {
  it('counts a Repair & Split as a repair, and a Split not', () => {
    const a = demo('a.dem');
    for (const [kind, repairs] of [[DEMO_JOB.REPAIR, true], [DEMO_JOB.REPAIR_SPLIT, true], [DEMO_JOB.SPLIT, false]]) {
      const end = beginDemoJob(a.path, kind);
      expect(isRepairJobRunning(a)).toBe(repairs);
      end();
    }
    expect(isRepairJobRunning(a)).toBe(false);
  });

  it('tells a watcher when a job begins, follows its demo and ends, until it stops', () => {
    const jobs = [];
    const stop = watchDemoJobs(() => jobs.push([demoJobOf(demo('a.dem')), demoJobOf(demo('b.dem'))]));
    const end = beginDemoJob('C:/demos/a.dem', DEMO_JOB.REPAIR);
    renameDemoJobs('C:/demos/a.dem', 'C:/demos/b.dem');
    end();
    stop();
    beginDemoJob('C:/demos/a.dem', DEMO_JOB.SPLIT)();
    expect(jobs).toEqual([[DEMO_JOB.REPAIR, null], [null, DEMO_JOB.REPAIR], [null, null]]);
  });
});

describe('which queued demos can be removed', () => {
  it('keeps a demo whose split is running, and the toast says it is being split', () => {
    const a = demo('two_maps.dem');
    const end = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    try {
      expect(refuseBusyDemos([a])).toEqual([]);
      expect(showToast).toHaveBeenCalledExactlyOnceWith(
        '"two_maps.dem" stays in the queue while it is being split or its maps are added. Remove it once that ends.', 'warning', 8000);
    } finally {
      end();
    }
  });

  it('keeps a demo whose repair is running, and the toast says it is being repaired', () => {
    const a = demo('damaged.dem');
    const end = beginDemoJob(a.path, DEMO_JOB.REPAIR);
    try {
      expect(refuseBusyDemos([a])).toEqual([]);
      expect(showToast.mock.calls[0][0]).toBe('"damaged.dem" stays in the queue while it is being repaired or its repair is added. Remove it once that ends.');
    } finally {
      end();
    }
  });

  it('lets the others go and counts the kept ones in one toast', () => {
    const [a, b, c] = [demo('a.dem'), demo('b.dem'), demo('c.dem')];
    const endA = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    const endB = beginDemoJob(b.path, DEMO_JOB.REPAIR);
    try {
      expect(refuseBusyDemos([a, b, c])).toEqual([c]);
      expect(showToast).toHaveBeenCalledExactlyOnceWith(
        '2 demos stay in the queue while they are being split or repaired. Remove them once that ends.', 'warning', 8000);
    } finally {
      endA();
      endB();
    }
  });

  it('lets every demo go with no toast when no job runs', () => {
    const demos = [demo('a.dem'), demo('b.dem')];
    expect(refuseBusyDemos(demos)).toEqual(demos);
    expect(showToast).not.toHaveBeenCalled();
  });

  it('keeps a demo pointed at another file while its split runs, until the split ends', () => {
    const a = demo('two_maps.dem');
    const end = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    const from = a.path;
    a.path = 'D:/copies/copy.dem';
    renameDemoJobs(from, a.path);
    expect(demoJobOf(a)).toBe(DEMO_JOB.SPLIT);
    expect(demoJobOf({ path: from })).toBeNull();
    end();
    expect(demoJobOf(a)).toBeNull();
  });

  it('lets a demo go once its job has ended', () => {
    const a = demo('a.dem');
    beginDemoJob(a.path, DEMO_JOB.SPLIT)();
    expect(demoJobOf(a)).toBeNull();
    expect(refuseBusyDemos([a])).toEqual([a]);
  });

  it('matches the job to its demo whatever the slashes and case of the path', () => {
    const end = beginDemoJob('C:\\Demos\\A.dem', DEMO_JOB.SPLIT);
    try {
      expect(demoJobOf(demo('a.dem'))).toBe(DEMO_JOB.SPLIT);
    } finally {
      end();
    }
  });

  it('keeps a demo while a second job of it still runs after the first ends', () => {
    const a = demo('a.dem');
    const endRepair = beginDemoJob(a.path, DEMO_JOB.REPAIR);
    const endSplit = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    endRepair();
    expect(demoJobOf(a)).toBe(DEMO_JOB.SPLIT);
    endSplit();
    expect(demoJobOf(a)).toBeNull();
  });

  it('tells a split running behind a repair of the same demo', () => {
    const a = demo('a.dem');
    const endRepair = beginDemoJob(a.path, DEMO_JOB.REPAIR);
    const endSplit = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    expect(demoJobOf(a)).toBe(DEMO_JOB.REPAIR);
    expect(isDemoJobRunning(a, DEMO_JOB.SPLIT)).toBe(true);
    endSplit();
    expect(isDemoJobRunning(a, DEMO_JOB.SPLIT)).toBe(false);
    endRepair();
  });

  it('ends a job once however many times its end is called', () => {
    const a = demo('a.dem');
    const endFirst = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    const endSecond = beginDemoJob(a.path, DEMO_JOB.SPLIT);
    endFirst();
    endFirst();
    expect(demoJobOf(a)).toBe(DEMO_JOB.SPLIT);
    endSecond();
    expect(demoJobOf(a)).toBeNull();
  });

  it('names one kept demo by its path when it has no name', () => {
    const end = beginDemoJob('C:/demos/x.dem', DEMO_JOB.SPLIT);
    try {
      expect(busyRemoveText([{ path: 'C:/demos/x.dem' }])).toBe(
        '"C:/demos/x.dem" stays in the queue while it is being split or its maps are added. Remove it once that ends.');
    } finally {
      end();
    }
  });
});

// Opening another project or starting a New Session while a job runs (#2262):
// the job would scan what it wrote into the new project. project_session.js
// asks this; project_session_demo_jobs.test.js covers its callers.
describe('whether the project can be replaced', () => {
  it('can with no toast when no job runs', () => {
    expect(refuseDuringDemoJobs()).toBe(false);
    expect(showToast).not.toHaveBeenCalled();
  });

  it('cannot while a job runs, and can again once it ends', () => {
    const end = beginDemoJob('C:/demos/two_maps.dem', DEMO_JOB.SPLIT);
    expect(refuseDuringDemoJobs()).toBe(true);
    end();
    expect(refuseDuringDemoJobs()).toBe(false);
    expect(showToast).toHaveBeenCalledOnce();
  });

  it('names the file the demo was pointed at since its job began', () => {
    const end = beginDemoJob('C:/demos/damaged.dem', DEMO_JOB.REPAIR);
    try {
      renameDemoJobs('C:/demos/damaged.dem', 'D:/copies/found.dem');
      expect(refuseDuringDemoJobs()).toBe(true);
      expect(showToast).toHaveBeenCalledExactlyOnceWith(
        '"found.dem" is being repaired or its repair is added: this project stays open until that ends.', 'warning', 8000);
    } finally {
      end();
    }
  });
});

describe('what the refusal to replace the project says', () => {
  it('counts the demos with the word that fits', () => {
    const W = STRINGS.WORKSPACE;
    expect(W.projectWhileJobsRefused(1)).toBe('1 demo is being split or repaired: this project stays open until that ends.');
    expect(W.projectWhileJobsRefused(2)).toBe('2 demos are being split or repaired: this project stays open until that ends.');
  });

  it('names a Repair & Split as both, since it holds the project through the split too', () => {
    const end = beginDemoJob('C:/demos/damaged.dem', DEMO_JOB.REPAIR_SPLIT);
    try {
      expect(refuseDuringDemoJobs()).toBe(true);
      expect(showToast).toHaveBeenCalledExactlyOnceWith(
        '"damaged.dem" is being repaired and split: this project stays open until that ends.', 'warning', 8000);
      // Its remove refusal reads as a Repair's, as it did.
      expect(busyRemoveText([demo('damaged.dem')])).toBe(
        '"damaged.dem" stays in the queue while it is being repaired or its repair is added. Remove it once that ends.');
    } finally {
      end();
    }
  });
});

// Split all and Repair all go on with this project's list between two
// demos, while no job runs yet (#2262).
describe('a Split all or Repair all run', () => {
  it('holds the project between its demos, and lets it go once it ends', () => {
    const end = beginDemoJobRun(DEMO_JOB.SPLIT);
    expect(refuseDuringDemoJobs()).toBe(true);
    expect(showToast).toHaveBeenCalledExactlyOnceWith(
      'Split all is running: this project stays open until it ends.', 'warning', 8000);
    end();
    end();
    expect(refuseDuringDemoJobs()).toBe(false);
  });

  it('names Repair all, and a demo whose job runs before the run', () => {
    const endRun = beginDemoJobRun(DEMO_JOB.REPAIR);
    expect(refuseDuringDemoJobs()).toBe(true);
    expect(showToast).toHaveBeenLastCalledWith(
      'Repair all is running: this project stays open until it ends.', 'warning', 8000);
    const endJob = beginDemoJob('C:/demos/damaged.dem', DEMO_JOB.REPAIR);
    expect(refuseDuringDemoJobs()).toBe(true);
    expect(showToast).toHaveBeenLastCalledWith(
      '"damaged.dem" is being repaired or its repair is added: this project stays open until that ends.', 'warning', 8000);
    endJob();
    endRun();
    expect(refuseDuringDemoJobs()).toBe(false);
  });
});

// Rescan Recent Sessions opens other sessions: a job begun meanwhile would
// end in one of them (#2262).
describe('a Split or Repair asked for while Rescan Recent Sessions runs', () => {
  it('is refused with a toast naming the demo, and starts once the run ends', () => {
    expect(refuseDemoJobDuringRescan('C:/demos/two_maps.dem')).toBe(false);
    expect(showToast).not.toHaveBeenCalled();
    const release = holdDemoJobsForRescan();
    expect(refuseDemoJobDuringRescan('C:/demos/two_maps.dem')).toBe(true);
    expect(showToast).toHaveBeenCalledExactlyOnceWith(
      '"two_maps.dem" can\'t be split or repaired while Rescan Recent Sessions runs. Try again once it ends.', 'warning', 8000);
    release();
    release();
    expect(refuseDemoJobDuringRescan('C:/demos/two_maps.dem')).toBe(false);
  });
});
