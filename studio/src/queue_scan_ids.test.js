import { describe, it, expect, vi, beforeEach } from 'vitest';

// Scans run one after another, and a scan's last progress event can land
// after the next scan has started: events carry their scan's id, and only the
// running scan's count (#1737).
const h = vi.hoisted(() => ({
  scans: [],
  onProgress: null,
  ends: [],
  cancelBtn: { disabled: true, addEventListener: () => {} },
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name, fn) => {
    if (name === 'scan_progress') h.onProgress = fn;
    return Promise.resolve(() => {});
  }),
}));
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
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => {
  const real = await orig();
  return {
    ...real,
    queueProgress: () => ({
      begin: () => 'job',
      show: vi.fn(),
      end: (_job, line) => h.ends.push(line),
    }),
  };
});

import { createQueueScan } from './queue_scan.js';

const outcome = { demos: [], unchanged: 0, copies: [], cancelled: false };
const complete = (scanId, skipped = []) => h.onProgress({
  payload: { scanId, scanned: 1, found: 0, status: 'Complete', cancelled: false, unchanged: 0, skipped },
});
const tick = () => new Promise((r) => setTimeout(r, 0));

describe('a scan ignores progress events from another scan', () => {
  beforeEach(() => {
    h.scans = [];
    h.ends = [];
    h.cancelBtn.disabled = true;
    vi.stubGlobal('document', {
      querySelector: (sel) => (sel === '#cancel-scan-btn' ? h.cancelBtn : null),
    });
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

  it('gives each scan its own id, passed to the backend', async () => {
    const { triggerAutoScan } = make();
    const first = triggerAutoScan(['a']);
    const second = triggerAutoScan(['b']);
    await tick();
    expect(h.scans).toHaveLength(1);
    h.scans[0].resolve(outcome);
    await first;
    await tick();
    expect(h.scans).toHaveLength(2);
    expect(h.scans[1].id).not.toBe(h.scans[0].id);
    h.scans[1].resolve(outcome);
    await second;
  });

  it('an earlier scan\'s final event changes neither the later scan\'s skipped count nor Cancel', async () => {
    const { triggerAutoScan } = make();
    const first = triggerAutoScan(['a']);
    const second = triggerAutoScan(['b']);
    await tick();
    const firstId = h.scans[0].id;
    h.scans[0].resolve(outcome);
    await first;
    await tick();
    // The second scan is running, with Cancel enabled.
    expect(h.scans).toHaveLength(2);
    h.cancelBtn.disabled = false;

    // The first scan's last event arrives late, with two demos skipped.
    complete(firstId, [{ name: 'x.dem', reason: 'bad' }, { name: 'y.dem', reason: 'bad' }]);
    expect(h.cancelBtn.disabled).toBe(false);

    h.scans[1].resolve(outcome);
    await second;
    expect(h.ends.at(-1)).not.toMatch(/could not be read/);
  });

  it('the running scan\'s own final event still counts', async () => {
    const { triggerAutoScan } = make();
    const run = triggerAutoScan(['a']);
    await tick();
    complete(h.scans[0].id, [{ name: 'x.dem', reason: 'bad' }]);
    expect(h.cancelBtn.disabled).toBe(true);
    h.scans[0].resolve(outcome);
    await run;
    expect(h.ends.at(-1)).toMatch(/1 could not be read/);
  });
});
