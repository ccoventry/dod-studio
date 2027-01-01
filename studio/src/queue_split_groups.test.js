import { describe, it, expect, vi, beforeEach } from 'vitest';

// Splitting a grouped demo part keeps the part in its group (#2263): the
// piece written for its first map takes the original's place inside the scan
// that adds the pieces, before that scan's match grouping would ask to group
// the parts again, as a repair's demo does (queue_repair_groups.test.js).
const h = vi.hoisted(() => ({ written: [] }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: async () => ({ written: h.written, left_out: [], cancelled: false }), demoSplitStatus: vi.fn(), demoRepairable: vi.fn(),
  filesExist: vi.fn(async (paths) => paths.map(() => true)),
}));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./split_carry.js', async (orig) => ({
  ...(await orig()), matchSplitHighlights: () => ({ carried: [], joined: [], setAside: [], holder: null }), carryReport: () => ({ log: [], toast: null }),
}));
vi.mock('./set_aside_work.js', async (orig) => ({ ...(await orig()), applyMatchedWork: () => new Map() }));
vi.mock('./take_index.js', () => ({ renameUidsInTakeIndex: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => 'job', show: vi.fn(), end: vi.fn(), ms: () => 0 }),
}));

const { createQueueSplit } = await import('./queue_split.js');

const demo = (name) => ({ path: `C:\\demos\\${name}.dem`, name: `${name}.dem`, file_key: `key-${name}`, streaks: [] });

// `leaveOut` names pieces the scan skips, as it does one queued already, or a
// file deleted since it was written.
function make(queued, order, leaveOut = []) {
  const t = { demos: queued, replaceInGroup: vi.fn((gone, piece) => order.push(['replace', gone.name, piece.name])) };
  t.split = createQueueSplit({
    getDemos: () => t.demos,
    removeDemo: (d) => { t.demos = t.demos.filter((x) => x !== d); },
    // The scan queues the new demos, runs the hook, then its grouping, and
    // resolves as queue_scan.js's scanFor does.
    scan: async (paths, { beforeGrouping, onAdded }) => {
      const scanned = paths.filter((p) => !leaveOut.includes(p));
      t.demos.push(...scanned.map((path) => demo(path.replace(/^.*\\|\.dem$/g, ''))));
      onAdded?.(scanned);
      beforeGrouping?.([], { cancelled: false });
      order.push('grouping');
      return { ok: true, cancelled: false, copies: [], added: scanned };
    },
    getTakeIndex: () => ({}),
    refreshQueue: vi.fn(),
    pickedDemosPresent: vi.fn(),
    replaceInGroup: t.replaceInGroup,
  });
  return t;
}

describe('splitting a grouped queued demo', () => {
  beforeEach(() => vi.clearAllMocks());

  it('puts its first map\'s piece in its place in its group before the scan groups the queue', async () => {
    const [p1, p2, p3] = [demo('p1'), demo('p2'), demo('p3')];
    h.written = [
      { path: 'C:\\demos\\p2_dod_flash.dem', index: 1 },
      { path: 'C:\\demos\\p2_dod_anzio.dem', index: 0 },
    ];
    const order = [];
    const t = make([p1, p2, p3], order);
    expect(await t.split.splitQueuedDemo(p2)).toBe(true);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_dod_anzio.dem'], 'grouping']);
    expect(t.replaceInGroup).toHaveBeenCalledTimes(1);
    expect(t.demos.map((d) => d.name)).toEqual(['p1.dem', 'p3.dem', 'p2_dod_anzio.dem', 'p2_dod_flash.dem']);
  });

  it('puts a first map\'s piece that was in the queue already in its place, though the scan does not add it (#2368)', async () => {
    const [p1, p2, piece] = [demo('p1'), demo('p2'), demo('p2_dod_anzio')];
    h.written = [
      { path: 'C:\\demos\\p2_dod_anzio.dem', index: 0 },
      { path: 'C:\\demos\\p2_dod_flash.dem', index: 1 },
    ];
    const order = [];
    const t = make([p1, p2, piece], order, ['C:\\demos\\p2_dod_anzio.dem']);
    expect(await t.split.splitQueuedDemo(p2)).toBe(true);
    expect(order).toEqual([['replace', 'p2.dem', 'p2_dod_anzio.dem'], 'grouping']);
    expect(t.replaceInGroup).toHaveBeenCalledWith(p2, piece);
  });

  it('touches no group when no piece was written for the first map', async () => {
    const p2 = demo('p2');
    h.written = [{ path: 'C:\\demos\\p2_dod_flash.dem', index: 1 }];
    const order = [];
    const t = make([p2], order);
    expect(await t.split.splitQueuedDemo(p2)).toBe(true);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
  });

  it('touches no group and keeps the row when the first map\'s piece is not in the queue after the scan', async () => {
    const p2 = demo('p2');
    h.written = [{ path: 'C:\\demos\\p2_dod_anzio.dem', index: 0 }];
    const order = [];
    const t = make([p2], order, ['C:\\demos\\p2_dod_anzio.dem']);
    expect(await t.split.splitQueuedDemo(p2)).toBe(false);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
    expect(t.demos).toEqual([p2]);
  });
});
