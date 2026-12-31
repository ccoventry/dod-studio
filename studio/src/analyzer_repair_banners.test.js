import { describe, it, expect, vi, beforeEach } from 'vitest';

// The Demo Analyzer's damage notice while the queue repairs the same demo
// (#1735): a repair started here meanwhile would write a second copy.
vi.mock('./analyzer_multimap.js', () => ({ renderMultiMapBanner: vi.fn() }));
vi.mock('./analyzer_damage.js', () => ({ renderDamageBanner: vi.fn() }));
vi.mock('./analyzer_repair.js', () => ({ repairAnalyzedDemo: vi.fn(async () => 'Repaired'), repairSplitAnalyzedDemo: vi.fn(async () => 'Split') }));
vi.mock('./repair_status.js', () => ({ repairableStatus: { last: vi.fn(() => true) } }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
globalThis.document = { querySelector: () => ({}) };

const { createRepairBanners } = await import('./analyzer_repair_banners.js');
const { renderDamageBanner } = await import('./analyzer_damage.js');
const { repairAnalyzedDemo, repairSplitAnalyzedDemo } = await import('./analyzer_repair.js');
const { repairableStatus } = await import('./repair_status.js');
const { DEMO_JOB, beginDemoJob, beginOutsideRepair } = await import('./queue_demo_jobs.js');
const { STRINGS } = await import('./strings.js');

const PATH = 'C:/demos/bad.dem';
const damaged = { file_path: PATH, demo_info: { damage: { read_up_to_secs: 10 } } };
const lastDraw = () => {
  const [, report, repair, repairSplit, opts] = renderDamageBanner.mock.lastCall;
  return { report, repair, repairSplit, queueBusy: opts?.queueBusy };
};
const banners = createRepairBanners({ onSplit: vi.fn(), relistFolderOf: vi.fn(), open: vi.fn() });

describe("the Demo Analyzer's repair notices", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    banners.clear();
  });

  it('give way while the queue repairs or splits the demo on show, and come back when that ends', () => {
    banners.show(PATH, damaged);
    expect(lastDraw().queueBusy).toBe(false);
    for (const kind of [DEMO_JOB.REPAIR, DEMO_JOB.REPAIR_SPLIT, DEMO_JOB.SPLIT]) {
      const end = beginDemoJob('c:\\demos\\BAD.dem', kind);
      expect(lastDraw().queueBusy).toBe(true);
      end();
      expect(lastDraw().queueBusy).toBe(false);
    }
  });

  it('give way from the start for a demo opened while its job runs, and stay for another demo', () => {
    const end = beginDemoJob(PATH, DEMO_JOB.REPAIR);
    banners.show(PATH, damaged);
    expect(lastDraw().queueBusy).toBe(true);
    banners.show('C:/demos/other.dem', { ...damaged, file_path: 'C:/demos/other.dem' });
    expect(lastDraw().queueBusy).toBe(false);
    end();
  });

  it('start no repair pressed while the queue\'s job runs, and say why', async () => {
    banners.show(PATH, damaged);
    const { repair, repairSplit } = lastDraw();
    const end = beginDemoJob(PATH, DEMO_JOB.REPAIR);
    expect(await repair(vi.fn())).toBe(STRINGS.REPAIR.QUEUE_BUSY);
    expect(await repairSplit(vi.fn())).toBe(STRINGS.REPAIR.QUEUE_BUSY);
    expect(repairAnalyzedDemo).not.toHaveBeenCalled();
    expect(repairSplitAnalyzedDemo).not.toHaveBeenCalled();
    end();
    expect(await repair(vi.fn())).toBe('Repaired');
  });

  it('start no repair pressed while the Damaged Demos tab repairs and splits it, and say why', async () => {
    banners.show(PATH, damaged);
    const end = beginOutsideRepair(PATH);
    expect(await lastDraw().repair(vi.fn())).toBe(STRINGS.REPAIR.ALREADY_RUNNING);
    expect(repairAnalyzedDemo).not.toHaveBeenCalled();
    end();
    expect(await lastDraw().repair(vi.fn())).toBe('Repaired');
  });

  it('keep the bar of a repair started here when a job of the queue begins', async () => {
    let finish;
    repairAnalyzedDemo.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    banners.show(PATH, damaged);
    const running = lastDraw().repair(vi.fn());
    renderDamageBanner.mockClear();
    const end = beginDemoJob(PATH, DEMO_JOB.REPAIR);
    end();
    expect(renderDamageBanner).not.toHaveBeenCalled();
    finish('Repaired');
    await running;
  });

  it('are drawn again when the repair found nothing to cut out, unless another demo is on show by then', async () => {
    banners.show(PATH, damaged);
    const { repair } = lastDraw();
    repairableStatus.last.mockReturnValue(false);
    renderDamageBanner.mockClear();
    await repair(vi.fn());
    expect(renderDamageBanner).toHaveBeenCalledTimes(1);
    banners.show('C:/demos/other.dem', damaged);
    renderDamageBanner.mockClear();
    await repair(vi.fn());
    expect(renderDamageBanner).not.toHaveBeenCalled();
    repairableStatus.last.mockReturnValue(true);
  });

  it('leave a whole demo\'s notices alone when a job begins', () => {
    banners.show(PATH, { file_path: PATH, demo_info: { damage: null } });
    renderDamageBanner.mockClear();
    beginDemoJob(PATH, DEMO_JOB.SPLIT)();
    expect(renderDamageBanner).not.toHaveBeenCalled();
  });
});
