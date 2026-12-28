import { describe, it, expect, vi, beforeEach } from 'vitest';

// Marks that change while the question whose marks to use waits or is open: two
// swaps can share a queued row, one putting its work there while the other asks
// about it (#2444). With the real question, its turn and the real carry; the
// dialog is a stand-in the test answers, and the scan one the test ends.
const h = vi.hoisted(() => ({ open: null, asked: [] }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), repairDemo: vi.fn(), demoSplitStatus: vi.fn(), demoRepairable: vi.fn(),
}));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({
  themedConfirm: vi.fn((text, options) => new Promise((resolve) => {
    h.open = { text, details: options.details.map((d) => d.secondary), answer: (id) => { h.open = null; resolve(id); } };
    h.asked.push(h.open);
  })),
  isThemedConfirmOpen: vi.fn(() => h.open !== null),
  isAnyDialogOpen: vi.fn(() => h.open !== null),
}));
vi.mock('./themed_confirm_turn.js', async (actual) => ({
  ...(await actual()), waitMs: () => new Promise((resolve) => { setTimeout(resolve, 1); }),
}));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(),
  queueProgress: vi.fn(() => ({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 })),
}));

const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');

const KILLS = [[[9000, 90, 'K98'], [9300, 93, 'BAR']], [[20000, 200, 'MP40'], [20400, 204, 'Colt']]];
/** A demo at `path` with one highlight per entry of `works`, that work on it. */
const row = (path, works) => ({
  path, name: path.split('/').at(-1), map_name: 'dod_anzio', tickrate: 100,
  streaks: works.map((work, i) => ({
    player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011', kills: KILLS[i], start_index: 0, end_index: 1, ...work,
  })),
});
const marksOf = (demo) => demo.streaks.map((s) => [s.curation, s.clipName]);
const lines = () => logFrontendEvent.mock.calls.map((c) => c[0]);
const opened = () => vi.waitFor(() => { expect(h.open).not.toBeNull(); return h.open; });

/** A queue whose scans add nothing and leave out the paths of `copyOf` (path ->
 *  row) as identical copies; one of a path in `waits` ends when `end(path)` is called. */
function queueOf(demos, copyOf, waits = []) {
  const ends = new Map();
  const held = new Map(waits.map((path) => [path, new Promise((resolve) => { ends.set(path, resolve); })]));
  const q = { demos: [...demos], end: (path) => ends.get(path)() };
  const app = {
    getDemos: () => q.demos, removeDemo: (d) => { q.demos = q.demos.filter((x) => x !== d); },
    getTakeIndex: () => ({}), refreshQueue: vi.fn(), renderQueue: vi.fn(), pickedDemosPresent: vi.fn(), copies: { remember: vi.fn() },
    scan: async (paths) => {
      await held.get(paths[0]);
      const copies = paths.filter((p) => copyOf[p]).map((path) => ({ demo: { path }, sameAs: copyOf[path], queued: true }));
      return { ok: true, cancelled: false, copies, copiesGone: [], added: [] };
    },
  };
  return Object.assign(q, { split: createQueueSplit(app), repair: createQueueRepair(app) });
}

const TWO_PIECE = 'C:/demos/two_split1_anzio.dem';
const THREE_PIECE = 'E:/more/three_split1_anzio.dem';
const X_REPAIRED = 'D:/usb/x_repaired.dem';

beforeEach(() => {
  vi.clearAllMocks();
  Object.assign(h, { open: null, asked: [] });
});

describe('two demos whose first map is the same queued copy (#2444)', () => {
  it("the second question lists what the first demo just put on the copy, and is asked once", async () => {
    const two = row('C:/demos/two.dem', [{ curation: 'Skip' }, { clipName: 'from two' }]);
    const three = row('E:/more/three.dem', [{ curation: 'Maybe' }, { clipName: 'from three' }]);
    const x = row('D:/usb/x.dem', [{ curation: 'Keep' }, {}]);
    const q = queueOf([two, three, x], { [TWO_PIECE]: x, [THREE_PIECE]: x });
    const first = q.split.addSplitPieces(two, ['two_split1_anzio.dem']);
    const second = q.split.addSplitPieces(three, ['three_split1_anzio.dem']);
    (await opened()).answer('original');
    expect(await first).toBe(true);
    expect(marksOf(x)).toEqual([['Skip', undefined], [undefined, 'from two']]);
    const question = await opened();
    expect(question.text).toMatch(/^x\.dem was already in the queue and takes the place of three\.dem\. 2 highlights have/);
    expect(question.details).toEqual([
      ['x.dem: Review: Skip', 'three.dem: Review: Maybe'],
      ['x.dem: Clip name: "from two"', 'three.dem: Clip name: "from three"'],
    ]);
    question.answer('queued');
    expect(await second).toBe(true);
    expect(h.asked).toHaveLength(2);
    expect(marksOf(x)).toEqual([['Skip', undefined], [undefined, 'from two']]);
    expect(q.demos).toEqual([x]);
    expect(lines().join('\n')).not.toMatch(/not answered|asking again/);
  });
});

describe('a queued copy that takes work while the question about its own repair is open (#2444)', () => {
  /** x.dem's Add its repair, whose question is open, and two.dem's Add its maps, whose first map is x.dem. */
  async function repairAsking({ x: xWorks, repaired: repairedWorks, two: twoWorks }) {
    const [x, repaired, two] = [row('D:/usb/x.dem', xWorks), row(X_REPAIRED, repairedWorks), row('C:/demos/two.dem', twoWorks)];
    const q = queueOf([two, x, repaired], { [TWO_PIECE]: x }, [TWO_PIECE]);
    const splitting = q.split.addSplitPieces(two, ['two_split1_anzio.dem']);
    const repairing = q.repair.addQueuedRepair(x, X_REPAIRED);
    const question = await opened();
    q.end(TWO_PIECE);
    await vi.waitFor(() => expect(q.demos).not.toContain(two));
    expect(await splitting).toBe(true);
    return { q, x, repaired, question, repairing };
  }

  it('asks again with the clip name that came in, and only that answer counts', async () => {
    const t = await repairAsking({
      x: [{ curation: 'Keep' }, {}], repaired: [{ curation: 'Skip' }, { clipName: 'own' }], two: [{}, { clipName: 'from two' }],
    });
    expect(t.question.details).toEqual([['x_repaired.dem: Review: Skip', 'x.dem: Review: Keep']]);
    t.question.answer('queued');
    const again = await opened();
    expect(again.text).toMatch(/^Something changed while you were choosing, so please look again\. /);
    expect(again.details).toEqual([
      ['x_repaired.dem: Review: Skip', 'x.dem: Review: Keep'],
      ['x_repaired.dem: Clip name: "own"', 'x.dem: Clip name: "from two"'],
    ]);
    expect(marksOf(t.repaired)).toEqual([['Skip', undefined], [undefined, 'own']]);
    expect(t.q.demos).toContain(t.x);
    again.answer('original');
    expect(await t.repairing).toBe(t.repaired);
    expect(marksOf(t.repaired)).toEqual([['Keep', undefined], [undefined, 'from two']]);
    expect(h.asked).toHaveLength(2);
    expect(lines()).toContainEqual(expect.stringContaining('asking again'));
  });

  it('is not asked again about work that fits beside its own, which moves along', async () => {
    const t = await repairAsking({
      x: [{ curation: 'Keep' }, {}], repaired: [{ curation: 'Skip' }, {}], two: [{}, { clipName: 'from two' }],
    });
    t.question.answer('queued');
    expect(await t.repairing).toBe(t.repaired);
    expect(marksOf(t.repaired)).toEqual([['Skip', undefined], [undefined, 'from two']]);
    expect(h.asked).toHaveLength(1);
  });

  it('Cancel is final, whatever came in', async () => {
    const t = await repairAsking({
      x: [{ curation: 'Keep' }, {}], repaired: [{ curation: 'Skip' }, { clipName: 'own' }], two: [{}, { clipName: 'from two' }],
    });
    t.question.answer(false);
    expect(await t.repairing).toBe(true);
    expect(t.q.demos).toEqual([t.x, t.repaired]);
    expect(marksOf(t.x)).toEqual([['Keep', undefined], [undefined, 'from two']]);
    expect(h.asked).toHaveLength(1);
  });
});
