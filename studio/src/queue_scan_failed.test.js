import { describe, it, expect, vi, beforeEach } from 'vitest';

// A scan puts "Scanning... please wait." in the queue table before the
// backend answers; every way a scan can end must take it down again.
const h = vi.hoisted(() => ({ log: () => {}, scan: null, table: { innerHTML: '' }, render: null }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  scanDirectory: (...a) => h.scan(...a),
  cancelScan: vi.fn(),
  logFrontendEvent: (...a) => h.log(...a),
}));
vi.mock('./master_pane.js', () => ({
  renderMasterList: (...a) => h.render(...a),
}));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./take_index.js', () => ({ renameUidsInTakeIndex: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { createQueueScan } from './queue_scan.js';
import { STRINGS } from './strings.js';

const PLACEHOLDER = STRINGS.MAIN.SCANNING_PLEASE_WAIT_ROW;

function make(queued = []) {
  const demos = [...queued];
  const scan = createQueueScan({
    getDemos: () => demos,
    setSelectedDemoIdx: vi.fn(),
    getSelectedDemoIdx: () => (demos.length ? 0 : null),
    selectDemoAndRenderDetail: vi.fn(),
    updateDemoFooter: vi.fn(),
    markProjectDirty: vi.fn(),
    readScanWorkers: () => 1,
    offerIdenticalCopies: vi.fn(),
    persistAppSettings: vi.fn(),
  });
  return { scan, demos };
}

describe('the queue table after a scan ends', () => {
  beforeEach(() => {
    h.table = { innerHTML: '' };
    // Stands in for master_pane.js: draws the queue, or its empty state.
    h.render = vi.fn((demos) => {
      h.table.innerHTML = demos.length ? `${demos.length} rows` : 'empty state';
    });
    vi.stubGlobal('document', {
      querySelector: (sel) => (sel === '#master-demo-table-body' ? h.table : null),
    });
  });

  it('a scan that fails (path not found) clears the scanning row: empty queue', async () => {
    h.scan = vi.fn().mockRejectedValue('Not found: a,b');
    const { scan } = make();
    expect(await scan.triggerAutoScan(['a,b'])).toBe(false);
    expect(h.table.innerHTML).not.toContain(PLACEHOLDER);
    expect(h.table.innerHTML).toBe('empty state');
  });

  it('a scan that fails leaves the queue showing what it held', async () => {
    h.scan = vi.fn().mockRejectedValue(new Error('parse error'));
    const { scan } = make([{ path: 'x.dem' }, { path: 'y.dem' }]);
    expect(await scan.triggerAutoScan(['z.dem'])).toBe(false);
    expect(h.table.innerHTML).toBe('2 rows');
    // The previous selection (the stub's first row), not null.
    expect(h.render).toHaveBeenLastCalledWith(expect.any(Array), 0, expect.any(Function));
  });

  it('a cancelled scan clears the scanning row', async () => {
    h.scan = vi.fn().mockResolvedValue({ demos: [], unchanged: 0, cancelled: true });
    const { scan } = make([{ path: 'x.dem' }]);
    expect(await scan.triggerAutoScan(['z.dem'])).toBe(true);
    expect(h.table.innerHTML).not.toContain(PLACEHOLDER);
  });

  it('a scan that finishes clears the scanning row', async () => {
    h.scan = vi.fn().mockResolvedValue({ demos: [], unchanged: 1 });
    const { scan } = make([{ path: 'x.dem' }]);
    await scan.triggerAutoScan(['x.dem']);
    expect(h.table.innerHTML).not.toContain(PLACEHOLDER);
  });

  it('two scans at once (several Split Maps): the one that ends last still finishes', async () => {
    let finishFirst;
    h.scan = vi.fn()
      .mockImplementationOnce(() => new Promise((resolve) => { finishFirst = resolve; }))
      .mockResolvedValueOnce({ demos: [], unchanged: 1 });
    const { scan } = make([{ path: 'x.dem' }]);
    const first = scan.triggerAutoScan(['a.dem']);
    // The second starts and ends while the first is still reading.
    expect(await scan.triggerAutoScan(['b.dem'])).toBe(true);
    finishFirst({ demos: [], unchanged: 1 });
    expect(await first).toBe(true);
  });

  it('a failing redraw does not hide the scan error', async () => {
    h.scan = vi.fn().mockRejectedValue('Not found: a');
    h.render = vi.fn(() => { throw new Error('dom gone'); });
    const { scan } = make();
    h.log = vi.fn();
    expect(await scan.triggerAutoScan(['a'])).toBe(false);
    expect(h.log).toHaveBeenCalledWith(STRINGS.MAIN.scanRedrawFailedLog(new Error('dom gone')));
  });
});
