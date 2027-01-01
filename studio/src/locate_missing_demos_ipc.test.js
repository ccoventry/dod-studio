// ipc_bridge.js's locateMissingDemos: a failed call is not "none are
// missing", and one search is not told of another's progress (#1964).

import { describe, it, expect, vi, beforeEach } from 'vitest';

const handlers = new Map();
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name, handler) => {
    handlers.set(name, handler);
    return () => handlers.delete(name);
  }),
}));

const { locateMissingDemos } = await import('./ipc_bridge.js');
const { invoke } = await import('@tauri-apps/api/core');

beforeEach(() => vi.clearAllMocks());

describe('locateMissingDemos', () => {
  it('answers null when the call fails', async () => {
    vi.spyOn(console, 'error').mockImplementationOnce(() => {});
    invoke.mockRejectedValueOnce('no');
    expect(await locateMissingDemos([], [])).toBeNull();
  });

  it('passes on its own progress only, and stops listening when it ends', async () => {
    const [onSearch, onSamePlace] = [vi.fn(), vi.fn()];
    invoke.mockImplementationOnce(async (_, { searchId }) => {
      const tell = (name, payload) => handlers.get(name)({ payload });
      tell('missing_demos_search', { id: searchId + 1, missing: 9 });
      tell('missing_demos_search', { id: searchId, missing: 3 });
      tell('missing_demos_same_place', { id: searchId + 1, done: 8, total: 9 });
      tell('missing_demos_same_place', { id: searchId, done: 1, total: 3 });
      return [];
    });
    expect(await locateMissingDemos([], [], { onSearch, onSamePlace })).toEqual([]);
    expect(onSearch.mock.calls).toEqual([[3]]);
    expect(onSamePlace.mock.calls).toEqual([[{ done: 1, total: 3 }]]);
    expect(handlers.size).toBe(0);
  });

  it('gives each search an id of its own', async () => {
    invoke.mockResolvedValue([]);
    await Promise.all([locateMissingDemos([], []), locateMissingDemos([], [])]);
    const [first, second] = invoke.mock.calls.map((c) => c[1].searchId);
    expect(first).not.toBe(second);
  });
});
