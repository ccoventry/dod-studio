import { describe, it, expect, vi, beforeEach } from 'vitest';

// Removing a queued demo while its Split or Repair runs (#2137): the job
// would scan its pieces or repaired copy back into the queue when it ends.
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { DEMO_JOB, beginDemoJob, busyRemoveText, demoJobOf, isDemoJobRunning, refuseBusyDemos, renameDemoJobs } = await import('./queue_demo_jobs.js');
const { showToast } = await import('./toast.js');

const demo = (name) => ({ path: `C:/demos/${name}`, name });

beforeEach(() => vi.clearAllMocks());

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
