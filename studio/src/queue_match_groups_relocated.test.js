import { describe, it, expect, vi, beforeEach } from 'vitest';

// A demo pointed at another file of the same recording gets its match and
// half back without a scan: its analyzer cache entry follows it, then the
// queue is grouped again (#1973).
const h = vi.hoisted(() => ({ order: [], followed: 1, grouping: null }));
vi.mock('./ipc_bridge.js', () => ({
  followRelocatedDemos: vi.fn(async () => { h.order.push('follow'); return h.followed; }),
  queueMatchGroups: vi.fn(async (paths) => {
    h.order.push('group');
    if (h.grouping) return h.grouping(paths);
    return { demos: paths.map((path) => ({ path, match_number: 1, half: 2 })), matches: [], split_halves: [] };
  }),
  queueMatchGroupsCancel: vi.fn(async () => {}),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./queue_progress.js', async (orig) => ({
  ...(await orig()), queueProgress: () => ({ begin: () => null, show: vi.fn(), end: vi.fn() }),
}));

import { createQueueMatchGroups } from './queue_match_groups.js';
import { followRelocatedDemos } from './ipc_bridge.js';

const moved = { path: 'E:/new/a.dem', file_key: 'k-a' };
const move = { from: 'C:/old/a.dem', to: 'E:/new/a.dem', file_key: 'k-a' };
const make = () => createQueueMatchGroups({ getDemos: () => [moved], renderQueue: vi.fn() });

describe('followRelocated', () => {
  beforeEach(() => {
    h.order = [];
    h.followed = 1;
    h.grouping = null;
    vi.clearAllMocks();
    delete moved.match_info;
  });

  it('follows the cache entries, then groups the queue again', async () => {
    await make().followRelocated([move]);
    expect(followRelocatedDemos).toHaveBeenCalledWith([move]);
    expect(h.order).toEqual(['follow', 'group']);
    expect(moved.match_info).toMatchObject({ match: 1, half: 2 });
  });

  it('groups nothing when no entry followed, so no match is taken away', async () => {
    h.followed = 0;
    await make().followRelocated([move]);
    expect(h.order).toEqual(['follow']);
    h.followed = null; // the command failed
    await make().followRelocated([move]);
    expect(h.order).toEqual(['follow', 'follow']);
  });

  it('does nothing for no moves', async () => {
    await make().followRelocated([]);
    expect(followRelocatedDemos).not.toHaveBeenCalled();
  });

  it('groups again when nothing followed while grouped by match', async () => {
    h.followed = 0;
    const groups = createQueueMatchGroups({ getDemos: () => [moved], renderQueue: vi.fn(), parseMissingByDefault: () => true });
    await groups.followRelocated([move]);
    expect(h.order).toEqual(['follow', 'group']);
  });

  it('a relocated demo\'s match keeps its number', async () => {
    // Two demos, each alone in a match, both pointed at copies; the backend
    // numbers matches by date, and dates the second one's first this time.
    const a = { path: 'C:/old/a.dem', file_key: 'k-a' };
    const b = { path: 'C:/old/b.dem', file_key: 'k-b' };
    const byPath = (order) => (paths) => ({
      demos: paths.map((path) => ({ path, match_number: order.indexOf(path.replace(/^.*\//, '')) + 1, half: 1 })),
      matches: order.map((name, i) => ({ number: i + 1, halves: [{ demos: paths.filter((p) => p.endsWith(name)) }] })),
      split_halves: [],
    });
    const groups = createQueueMatchGroups({ getDemos: () => [a, b], renderQueue: vi.fn() });
    h.grouping = byPath(['a.dem', 'b.dem']);
    await groups.regroup();
    expect([a.match_info.match, b.match_info.match]).toEqual([1, 2]);

    a.path = 'E:/new/a.dem';
    b.path = 'E:/new/b.dem';
    h.grouping = byPath(['b.dem', 'a.dem']);
    await groups.followRelocated([
      { from: 'C:/old/a.dem', to: a.path, file_key: 'k-a' },
      { from: 'C:/old/b.dem', to: b.path, file_key: 'k-b' },
    ]);
    expect([a.match_info.match, b.match_info.match]).toEqual([1, 2]);
  });

  /** Three demos, each alone in a match, and the backend's answer when it
   *  dates the matches in `order`. */
  function threeMatches() {
    const names = ['a.dem', 'b.dem', 'c.dem'];
    const demos = names.map((name) => ({ path: `C:/old/${name}`, file_key: `k-${name}` }));
    const byPath = (order) => (paths) => {
      const here = order.filter((name) => paths.some((p) => p.endsWith(name)));
      return {
        demos: paths.map((path) => ({ path, match_number: here.indexOf(path.replace(/^.*\//, '')) + 1, half: 1 })),
        matches: here.map((name, i) => ({ number: i + 1, halves: [{ demos: paths.filter((p) => p.endsWith(name)) }] })),
        split_halves: [],
      };
    };
    const locate = (d) => {
      const from = d.path;
      d.path = from.replace('C:/old', 'E:/new');
      d.missing = false;
      return { from, to: d.path, file_key: d.file_key };
    };
    const groups = createQueueMatchGroups({ getDemos: () => demos, renderQueue: vi.fn() });
    return { names, demos, byPath, locate, groups, numbers: () => demos.map((d) => d.match_info?.match) };
  }

  it('demos relocated one after another keep their match numbers', async () => {
    // Three demos, each alone in a match. Their folder moves: one is pointed
    // at its new file, and the others only after the queue was grouped again.
    const { names, demos, byPath, locate, groups, numbers } = threeMatches();
    h.grouping = byPath(names);
    await groups.regroup();
    expect(numbers()).toEqual([1, 2, 3]);

    // Dated the other way round from here on, so a lost number would show.
    h.grouping = byPath(['c.dem', 'b.dem', 'a.dem']);
    demos.forEach((d) => { d.missing = true; });
    await groups.followRelocated([locate(demos[0])]);
    // A new match meanwhile takes none of the missing demos' numbers.
    const added = { path: 'E:/new/d.dem', file_key: 'k-d' };
    demos.push(added);
    h.grouping = byPath(['d.dem', 'c.dem', 'b.dem', 'a.dem']);
    await groups.regroup();
    expect(added.match_info.match).toBe(4);
    await groups.followRelocated([locate(demos[1]), locate(demos[2])]);
    expect(numbers()).toEqual([1, 2, 3, 4]);
  });

  it('demos relocated while a grouping runs keep their match numbers', async () => {
    const { names, demos, byPath, locate, groups, numbers } = threeMatches();
    h.grouping = byPath(names);
    await groups.regroup();
    demos.forEach((d) => { d.missing = true; });

    // The grouping after the first relocation waits, and the others are
    // pointed at their files before it answers.
    const answer = byPath(['c.dem', 'b.dem', 'a.dem']);
    let release;
    const gate = new Promise((resolve) => { release = resolve; });
    h.grouping = async (paths) => { await gate; return answer(paths); };
    const first = groups.followRelocated([locate(demos[0])]);
    await vi.waitFor(() => expect(h.order.filter((o) => o === 'group')).toHaveLength(2));
    const second = groups.followRelocated([locate(demos[1]), locate(demos[2])]);
    release();
    await Promise.all([first, second]);
    await vi.waitFor(() => expect(numbers()).toEqual([1, 2, 3]));
  });
});
