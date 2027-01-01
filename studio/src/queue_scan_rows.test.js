import { describe, it, expect, vi, beforeEach } from 'vitest';

// Which row a demo scanned again goes to: the one it has, however its path is
// written, and none when the user took the demo out while it was read.
const h = vi.hoisted(() => ({ finish: null, known: null, log: [] }));

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  scanDirectory: (_id, _paths, known) => new Promise((resolve) => { h.known = known; h.finish = resolve; }),
  cancelScan: vi.fn(),
  logFrontendEvent: (line) => h.log.push(line),
}));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./detail_pane.js', async () => ({ updateStreakVisuals: (await import('./streak_visuals.js')).updateStreakVisuals }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./repair_status.js', () => ({ forgetRepairTry: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn() }),
}));

import { createQueueScan } from './queue_scan.js';
import { HIGHLIGHTS_VERSION } from './scan_version.js';

const highlight = (more = {}) => ({ player_index: 1, kills: [[1000, 10, 'K98']], start_index: 0, end_index: 0, status: 'None', ...more });
const demo = (path, file_key, streaks = [highlight()]) => ({ path, name: 'x.dem', file_key, streaks: streaks.map((s) => ({ ...s, source_demo: path })) });

describe('a queued demo scanned again', () => {
  beforeEach(() => vi.stubGlobal('document', { querySelector: () => null }));

  /** Scans `paths` with `demos` queued: `meanwhile` happens while the files are read. */
  async function scan(demos, paths, found, meanwhile = () => {}, options = undefined) {
    const { triggerAutoScan } = createQueueScan({
      getDemos: () => demos, setSelectedDemoIdx: vi.fn(), getSelectedDemoIdx: () => null, selectDemoAndRenderDetail: vi.fn(),
      updateDemoFooter: vi.fn(), markProjectDirty: vi.fn(), readScanWorkers: () => 1, offerIdenticalCopies: vi.fn(),
      persistAppSettings: vi.fn(), getTakeIndex: () => ({}),
    });
    const run = triggerAutoScan(paths, options);
    await vi.waitFor(() => expect(h.finish).toBeTruthy());
    meanwhile();
    h.finish({ demos: found, unchanged: 0, copies: [], cancelled: false });
    h.finish = null;
    await run;
  }

  it('keeps its row and its marks when its path is written another way', async () => {
    const demos = [demo('D:\\Demos\\A.dem', '1-a', [highlight({ curation: 'Keep' })]), demo('D:\\Demos\\B.dem', '2-b')];
    await scan(demos, ['d:/demos/a.dem'], [demo('d:/demos/a.dem', '1-a')]);
    expect(demos.map((d) => d.path)).toEqual(['D:\\Demos\\A.dem', 'D:\\Demos\\B.dem']);
    expect(demos[0].streaks).toEqual([expect.objectContaining({ curation: 'Keep', source_demo: 'D:\\Demos\\A.dem' })]);
  });

  it('gets the scan on the row it was asked for when a file has two rows', async () => {
    const demos = [demo('D:\\Demos\\A.dem', '1-a', [highlight({ curation: 'Keep' })]), demo('d:/demos/a.dem', '1-a')];
    const [, other] = demos;
    const again = demo('D:\\Demos\\A.dem', '1-a');
    await scan(demos, ['D:\\Demos\\A.dem'], [again]);
    expect(demos[0]).toBe(again);
    expect(again.streaks[0].curation).toBe('Keep');
    expect(demos[1]).toBe(other);

    const otherAgain = demo('d:/demos/a.dem', '1-a');
    await scan(demos, ['d:/demos/a.dem'], [otherAgain]);
    expect(demos).toEqual([again, otherAgain]);
    expect(demos[0]).toBe(again);
  });

  it('is read again while either of its two rows is outdated', async () => {
    const current = {
      map_name: 'dod_anzio', teams: [], signon_maps: [], no_camera_data: false, damage: null, lost_directory: false, highlights_version: HIGHLIGHTS_VERSION,
    };
    const demos = [demo('D:\\Demos\\A.dem', '1-a', []), { ...demo('d:/demos/a.dem', '1-a', []), ...current }, { ...demo('D:\\b.dem', '2-b', []), ...current }];
    await scan(demos, ['D:\\Demos'], []);
    expect(h.known.map((d) => d.outdated)).toEqual([true, true, false]);
  });

  it('is one new row when one scan finds it under two ways to write its path', async () => {
    const demos = [];
    await scan(demos, ['D:\\Demos', 'd:/demos/a.dem'], [demo('D:\\Demos\\A.dem', '1-a'), demo('d:/demos/a.dem', '1-a')]);
    expect(demos.map((d) => d.path)).toEqual(['D:\\Demos\\A.dem']);
  });

  it('stays out when it was cleared from the queue meanwhile', async () => {
    const demos = [demo('D:\\a.dem', '1-a', [highlight({ curation: 'Keep' })]), demo('D:\\b.dem', '2-b')];
    const again = [demo('D:\\a.dem', '1-a'), demo('D:\\b.dem', '2-b')];
    await scan(demos, ['D:\\a.dem', 'D:\\b.dem'], again, () => demos.splice(0, 1));
    expect(demos.map((d) => d.path)).toEqual(['D:\\b.dem']);
    expect(h.log.join('\n')).toContain('2 demos read, 0 unchanged, 1 left out as removed from the queue meanwhile');
  });

  it('comes back for a swap, which asked for it itself', async () => {
    const [original, piece] = [demo('D:\\whole.dem', '1-a'), demo('D:\\piece.dem', '2-b')];
    const demos = [original, piece];
    await scan(demos, ['D:\\piece.dem'], [demo('D:\\piece.dem', '2-b')], () => demos.splice(1, 1), { besides: original });
    expect(demos.map((d) => d.path)).toEqual(['D:\\whole.dem', 'D:\\piece.dem']);
  });
});
