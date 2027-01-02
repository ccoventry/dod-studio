import { describe, it, expect, vi, beforeEach } from 'vitest';

// A rescan makes every highlight anew, with its kill count, length and weapons for all of
// its kills. One whose Kill Range was narrowed keeps the range, so those have to follow it.
const h = vi.hoisted(() => ({ outcome: null }));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  scanDirectory: () => Promise.resolve(h.outcome),
  cancelScan: vi.fn(),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./master_pane.js', () => ({ renderMasterList: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ refreshMapWarnings: vi.fn() }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: vi.fn() }));
vi.mock('./detail_pane.js', async () => ({ updateStreakVisuals: (await import('./streak_visuals.js')).updateStreakVisuals, shownDemos: () => [] }));
vi.mock('./rescan_estimate.js', () => ({ learnFromScan: () => null }));
vi.mock('./progress_view.js', async (orig) => ({ ...(await orig()), readLastRun: () => 0, rememberLastRun: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./repair_status.js', () => ({ forgetRepairTry: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn() }),
}));

import { createQueueScan } from './queue_scan.js';
import { updateStreakVisuals } from './streak_visuals.js';

const PATH = 'D:/demos/match.dem';
const KILLS = [[1000, 10, 'K98'], [3700, 37, 'Luger'], [5500, 55, 'Spade']];
/** The three-kill highlight as a scan lists it, `more` being the user's work on it. */
function highlight(more = {}) {
  const streak = { player_index: 1, kills: KILLS.map((k) => [...k]), start_index: 0, end_index: 2, status: 'None', ...more };
  updateStreakVisuals(streak);
  return streak;
}
const demo = (streak) => ({ path: PATH, name: 'match.dem', file_key: '100-a', streaks: [streak] });
const words = ({ start_tick, end_tick, kill_count, duration_string, timeline_string }) => ({ start_tick, end_tick, kill_count, duration_string, timeline_string });

describe('a rescanned highlight', () => {
  beforeEach(() => vi.stubGlobal('document', { querySelector: () => null }));

  async function rescan(queued) {
    const demos = [demo(queued)];
    h.outcome = { demos: [demo(highlight())], unchanged: 0, copies: [], cancelled: false };
    const { triggerAutoScan } = createQueueScan({
      getDemos: () => demos, setSelectedDemoIdx: vi.fn(), getSelectedDemoIdx: () => null, selectDemoAndRenderDetail: vi.fn(),
      updateDemoFooter: vi.fn(), markProjectDirty: vi.fn(), readScanWorkers: () => 1, offerIdenticalCopies: vi.fn(),
      persistAppSettings: vi.fn(), getTakeIndex: () => ({}),
    });
    await triggerAutoScan([PATH]);
    return demos[0].streaks[0];
  }

  it('says the kills of the narrowed Kill Range it keeps, not all of them', async () => {
    const queued = highlight({ start_index: 1, end_index: 2, curation: 'Keep', notes: 'the last two' });
    const after = await rescan(queued);
    expect(after).not.toBe(queued);
    expect(after).toMatchObject({ start_index: 1, end_index: 2, curation: 'Keep', notes: 'the last two' });
    expect(words(after)).toEqual({ start_tick: 3700, end_tick: 5500, kill_count: 2, duration_string: '0:18', timeline_string: 'Luger, (+0:18) Spade' });
  });

  it('says all its kills when only its mark was carried', async () => {
    expect(words(await rescan(highlight({ curation: 'Keep' })))).toEqual(words(highlight()));
  });
});
