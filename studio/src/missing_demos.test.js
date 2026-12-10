import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./pick_path.js', () => ({ isPickingPath: () => false }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./master_pane.js', () => ({ setMissingDemosView: vi.fn() }));

const { createMissingDemos } = await import('./missing_demos.js');
const { setMissingDemosView } = await import('./master_pane.js');
const { showToast } = await import('./toast.js');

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

// A click on Look again in a window that was in the background starts both
// looks: they must know of each other, or the same files are said twice.
describe('the look on focus and Look again together', () => {
  const settle = async () => { for (let i = 0; i < 20; i += 1) await Promise.resolve(); };

  function setUp() {
    globalThis.document = {
      querySelector: () => null,
      createElement: () => {
        const on = {};
        return { addEventListener: (type, run) => { on[type] = run; }, click: () => on.click({ stopPropagation() {} }) };
      },
    };
    const demos = ['a', 'b'].map((n) => ({ name: `${n}.dem`, path: `G:/${n}.dem`, file_key: n, missing: true, match_info: {} }));
    const target = new EventTarget();
    const exists = vi.fn(async (paths) => paths.map(() => true));
    const markDemosBack = (back) => back.forEach((d) => { d.missing = false; });
    const lookForMoved = vi.fn(async (rows) => ({ found: [], unfound: rows.map((demo) => ({ demo })), back: [] }));
    createMissingDemos({
      getDemos: () => demos,
      projectDemos: { markDemosBack, markDemosGone: async () => [], lookForMoved },
      refreshQueue: vi.fn(),
      recheck: { exists, target },
    });
    const view = setMissingDemosView.mock.calls.at(-1)[0];
    const toasts = () => showToast.mock.calls.map((c) => c[0]);
    showToast.mockClear();
    return { demos, target, exists, lookForMoved, view, toasts };
  }

  it('Look again waits for the focus look, and only the rest is said by that one', async () => {
    const { demos, target, exists, lookForMoved, view, toasts } = setUp();
    let answer;
    exists.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    target.dispatchEvent(new Event('focus'));
    await settle();
    view.lookAgainButton(demos[0]).click();
    await settle();
    expect(lookForMoved).not.toHaveBeenCalled();
    answer([true, true]);
    await settle();
    expect(toasts().sort()).toEqual(['1 demo is back.', 'a.dem is back.']);
    expect(lookForMoved).not.toHaveBeenCalled();
  });

  it('no focus look starts while Look again runs', async () => {
    const { demos, target, exists, lookForMoved, view } = setUp();
    let answer;
    lookForMoved.mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    view.lookAgainButton(demos[0]).click();
    await settle();
    target.dispatchEvent(new Event('focus'));
    await settle();
    expect(exists).not.toHaveBeenCalled();
    answer({ found: [], unfound: [], back: [] });
    await settle();
  });
});
