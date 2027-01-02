import { describe, it, expect, vi, beforeEach } from 'vitest';

// scanFor's whole result says whether Cancel stopped the scan, so a Split's
// or Repair's scan can keep the original row (queue_swap.js, #1735).
const h = vi.hoisted(() => ({ scans: [] }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  // Each call stays pending until the test settles it.
  scanDirectory: (id, ...rest) => new Promise((resolve) => { h.scans.push({ id, rest, resolve }); }),
  cancelScan: vi.fn(),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./take_index.js', () => ({ renameUidsInTakeIndex: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn(), shownDemos: () => [] }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => {
  const real = await orig();
  return {
    ...real,
    queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn() }),
  };
});

import { createQueueScan } from './queue_scan.js';

const tick = () => new Promise((r) => setTimeout(r, 0));

describe('scanFor', () => {
  beforeEach(() => {
    h.scans = [];
    vi.stubGlobal('document', { querySelector: () => null });
  });

  function make() {
    const demos = [];
    return createQueueScan({
      getDemos: () => demos,
      setSelectedDemoIdx: vi.fn(),
      getSelectedDemoIdx: () => null,
      selectDemoAndRenderDetail: vi.fn(),
      updateDemoFooter: vi.fn(),
      markProjectDirty: vi.fn(),
      readScanWorkers: () => 1,
      offerIdenticalCopies: vi.fn(),
      persistAppSettings: vi.fn(),
    });
  }

  const scanned = (name) => ({ path: `C:/demos/${name}`, name, streaks: [] });

  it('says a scan Cancel stopped was cancelled, also when it had added demos', async () => {
    const { scanFor } = make();
    const run = scanFor(['C:/demos/a.dem', 'C:/demos/b.dem']);
    await tick();
    h.scans[0].resolve({ demos: [scanned('a.dem')], unchanged: 0, copies: [], cancelled: true });
    expect(await run).toMatchObject({ ok: true, cancelled: true, addedNothingCancelled: false });
  });

  it('says a scan that ran to its end was not cancelled', async () => {
    const { scanFor } = make();
    const run = scanFor(['C:/demos/a.dem']);
    await tick();
    h.scans[0].resolve({ demos: [scanned('a.dem')], unchanged: 0, copies: [], cancelled: false });
    expect(await run).toMatchObject({ ok: true, cancelled: false });
  });

  it('reports the demos it put in as new rows, not the ones it rescanned, and tells onAdded as soon as they are in', async () => {
    const demos = [scanned('queued.dem')];
    const { scanFor } = createQueueScan({
      getDemos: () => demos, setSelectedDemoIdx: vi.fn(), getSelectedDemoIdx: () => null,
      selectDemoAndRenderDetail: vi.fn(), updateDemoFooter: vi.fn(), markProjectDirty: vi.fn(),
      readScanWorkers: () => 1, offerIdenticalCopies: vi.fn(), persistAppSettings: vi.fn(),
    });
    const onAdded = vi.fn();
    const run = scanFor(['C:/demos'], { onAdded });
    await tick();
    h.scans[0].resolve({ demos: [scanned('queued.dem'), scanned('new.dem')], unchanged: 0, copies: [], cancelled: true });
    expect(await run).toMatchObject({ cancelled: true, added: ['C:/demos/new.dem'] });
    expect(onAdded).toHaveBeenCalledWith(['C:/demos/new.dem']);
  });

  it('reports nothing added for no paths', async () => {
    expect(await make().scanFor([])).toMatchObject({ ok: false, added: [] });
  });
});
