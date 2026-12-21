import { describe, it, expect, vi, beforeEach } from 'vitest';

// A demo pointed at another file of the same recording gets its match and
// half back without a scan: its analyzer cache entry follows it, then the
// queue is grouped again (#1973).
const h = vi.hoisted(() => ({ order: [], followed: 1 }));
vi.mock('./ipc_bridge.js', () => ({
  followRelocatedDemos: vi.fn(async () => { h.order.push('follow'); return h.followed; }),
  queueMatchGroups: vi.fn(async (paths) => {
    h.order.push('group');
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
});
