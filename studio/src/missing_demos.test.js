import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./master_pane.js', () => ({ setMissingDemosView: vi.fn() }));

const { createMissingDemos } = await import('./missing_demos.js');

describe('demos back in their place', () => {
  // Grouping again from the cache takes the match and half from a demo that
  // was located since, so it runs only for one that has none.
  it.each([
    ['group the queue again when one has no match yet', undefined, 1],
    ['leave the groups alone when each has its match', { match: 1, half: 1 }, 0],
  ])('%s', async (_, matchInfo, times) => {
    const demo = { name: 'a.dem', path: 'G:/a.dem', missing: true, match_info: matchInfo };
    const regroup = vi.fn();
    const { lookMissing } = createMissingDemos({
      getDemos: () => [demo],
      projectDemos: { markDemosBack: (back) => back.forEach((d) => { d.missing = false; }), markDemosGone: async () => [] },
      refreshQueue: vi.fn(),
      regroup,
      recheck: { exists: async () => [true], target: new EventTarget() },
    });
    expect(await lookMissing([demo])).toEqual([]);
    expect(regroup).toHaveBeenCalledTimes(times);
  });
});
