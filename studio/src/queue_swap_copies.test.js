import { describe, it, expect, vi, beforeEach } from 'vitest';

// A Split's piece or a repaired copy that the scan left out as an identical
// copy of a demo queued from another folder: that queued row stands for it, by
// the rule a piece queued before follows (#2444). With the real copies question
// (project_demos.js) and the real carry; only the scan itself is a stand-in.
const h = vi.hoisted(() => ({ repairFirst: null, gone: [] }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(), splitDemoAuto: vi.fn(), repairDemo: vi.fn(), demoSplitStatus: vi.fn(), demoRepairable: vi.fn(),
  locateMissingDemos: vi.fn(), matchDemoFiles: vi.fn(), changedDemos: vi.fn(),
  filesExist: vi.fn(async (paths) => paths.map((path) => !h.gone.includes(path))),
}));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn(), repairSplitDoneText: vi.fn(() => 'Repaired and split') }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./cut_off_demos.js', () => ({ setCutOffRepair: (repair) => { h.repairFirst = repair; } }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
// The copies question's answer, and whose marks to use.
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(), isThemedConfirmOpen: vi.fn(() => false) }));
vi.mock('./themed_confirm_turn.js', () => ({ confirmInTurn: vi.fn(), waitMs: vi.fn(), TURN_POLL_MS: 1 }));
vi.mock('./queue_progress.js', () => ({
  SPLIT_SHARE: 70, nest: vi.fn(), placed: vi.fn(),
  queueProgress: vi.fn(() => ({ begin: vi.fn(), show: vi.fn(), end: vi.fn(), ms: () => 0 })),
}));

const { createQueueSplit } = await import('./queue_split.js');
const { createQueueRepair } = await import('./queue_repair.js');
const { createProjectDemos } = await import('./project_demos.js');
const { logFrontendEvent, splitDemoAuto, repairDemo } = await import('./ipc_bridge.js');
const { repairThenSplit } = await import('./repair_split.js');
const { themedConfirm } = await import('./themed_confirm.js');
const { confirmInTurn } = await import('./themed_confirm_turn.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

const player = { player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011' };
const KILLS = { first: [[9000, 90, 'K98'], [9300, 93, 'BAR']], second: [[20000, 200, 'MP40'], [20400, 204, 'Colt']] };
const highlight = (work = {}, kills = KILLS.first) => ({ ...player, kills, start_index: 0, end_index: kills.length - 1, ...work });
const row = (path, streaks = []) => ({ path, name: path.split('/').at(-1), map_name: 'dod_anzio', tickrate: 100, streaks });

const PIECES = ['C:/demos/two_split1_anzio.dem', 'C:/demos/two_split2_flash.dem'];
const REPAIRED = 'C:/demos/two_repaired.dem';
const TWIN = 'D:/usb/anzio.dem';
const written = () => PIECES.map((path, index) => ({ path, index }));
const lines = () => logFrontendEvent.mock.calls.map((c) => c[0]);

/**
 * A queue with `demos`, whose scan leaves out the paths in `copyOf` (path ->
 * row) as identical copies, asks project_demos.js's question about them as
 * scanFor does, and adds the others. `during` runs once the question is
 * answered: what happened to the queue meanwhile.
 */
function queueOf(demos, { copyOf = new Map(), during = null, gone = [], cancelled = false } = {}) {
  h.gone = gone;
  const q = { demos: [...demos], takes: {}, groups: [] };
  const app = {
    getDemos: () => q.demos,
    removeDemo: (d) => { q.demos = q.demos.filter((x) => x !== d); },
    getTakeIndex: () => q.takes,
    refreshQueue: vi.fn(), renderQueue: vi.fn(), pickedDemosPresent: vi.fn(),
    replaceInGroup: vi.fn((from, to) => { q.groups.push([from.name, to.name]); }),
    copies: { remember: vi.fn() },
  };
  const { offerIdenticalCopies } = createProjectDemos({ ...app, getScanPaths: () => [], scan: vi.fn(), progress: { begin: vi.fn(), end: vi.fn() } });
  app.scan = vi.fn(async (paths, { onAdded, beforeGrouping } = {}) => {
    const isQueued = (p) => q.demos.some((d) => d.path === p);
    const copies = paths.filter((p) => copyOf.has(p)).map((p) => ({ demo: { path: p, name: p.split('/').at(-1) }, sameAs: copyOf.get(p), queued: true }));
    const added = paths.filter((p) => !copyOf.has(p) && !gone.includes(p) && !isQueued(p)).map((p) => row(p, [highlight()]));
    q.demos.push(...added);
    if (added.length > 0) {
      onAdded?.(added.map((d) => d.path));
      beforeGrouping?.(added, { cancelled, copies });
    }
    if (copies.length > 0) await offerIdenticalCopies(copies, true);
    await during?.(q);
    return { ok: true, cancelled, copies, copiesGone: [], added: added.map((d) => d.path) };
  });
  const split = createQueueSplit(app);
  const repair = createQueueRepair(app);
  return Object.assign(q, { app, split, repair });
}

/** Every way a demo is replaced by what was written from it: the path its
 *  first map's copy has, and how to start it. */
const WAYS = [
  ['Split', PIECES[0], (q, demo) => {
    splitDemoAuto.mockResolvedValueOnce({ written: written(), left_out: [], cancelled: false });
    return q.split.splitQueuedDemo(demo);
  }],
  ['Add its maps', PIECES[0], (q, demo) => q.split.addSplitPieces(demo, PIECES.map((p) => p.split('/').at(-1)))],
  ['Repair & Split', PIECES[0], (q, demo) => {
    repairThenSplit.mockResolvedValueOnce({ result: { verdict: 'repaired', written: REPAIRED, holes: [1] }, written: written() });
    return q.repair.repairAndSplitQueuedDemo(demo);
  }],
  ['Repair', REPAIRED, (q, demo) => {
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: REPAIRED, holes: [], percent_kept: 99 });
    return q.repair.repairQueuedDemo(demo);
  }],
  ['Repair first', REPAIRED, (q, demo) => {
    repairDemo.mockResolvedValueOnce({ verdict: 'repaired', written: REPAIRED, holes: [], percent_kept: 99 });
    return h.repairFirst(demo);
  }],
  ['Add its repair', REPAIRED, (q, demo) => q.repair.addQueuedRepair(demo, REPAIRED)],
];

beforeEach(() => {
  vi.resetAllMocks();
  themedConfirm.mockResolvedValue(false);
});

describe.each(WAYS)('%s, whose new demo is an identical copy of a demo queued from another folder (#2444)', (way, copyPath, start) => {
  it('fills in the marks the queued copy lacks without asking, moves the takes, and takes the original out', async () => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Keep', notes: 'old', status: 'Captured' })]);
    const twin = row(TWIN, [highlight()]);
    const q = queueOf([original, twin], { copyOf: new Map([[copyPath, twin]]) });
    q.takes = { 't1/take_1': ['C:/demos/two.dem#3#9000#9300'] };
    const answer = await start(q, original);
    if (copyPath === REPAIRED) expect(answer).toBe(twin);
    else expect(answer).toBe(true);
    expect(q.demos).toContain(twin);
    expect(q.demos).not.toContain(original);
    expect(twin.path).toBe(TWIN);
    expect(twin.streaks[0]).toMatchObject({ curation: 'Keep', notes: 'old', status: 'Captured' });
    expect(q.takes).toEqual({ 't1/take_1': [`${TWIN}#3#9000#9300`] });
    expect(confirmInTurn).not.toHaveBeenCalled();
    expect(lines()).toContain(`[queue] two.dem: anzio.dem, in the queue already, is identical to ${copyPath.split('/').at(-1)} and stands for it`);
    expect(lines().join('\n')).not.toMatch(/NOT KEPT|shorter than a minute|kept in the queue/);
  });

  it.each([['switched to the new file', true], ['left at its own file', false]])('asks once when the marks differ, the queued row %s', async (_, switched) => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' }), highlight({ clipName: 'mine' }, KILLS.second)]);
    const twin = row(TWIN, [highlight({ curation: 'Keep' }), highlight({ clipName: 'ace' }, KILLS.second)]);
    const q = queueOf([original, twin], { copyOf: new Map([[copyPath, twin]]) });
    q.takes = { own: [`${TWIN}#3#9000#9300`], old: ['C:/demos/two.dem#3#9000#9300'] };
    themedConfirm.mockResolvedValue(switched);
    confirmInTurn.mockResolvedValueOnce('original');
    await start(q, original);
    expect(confirmInTurn).toHaveBeenCalledTimes(1);
    const [text, { details }] = confirmInTurn.mock.calls[0];
    const path = switched ? copyPath : TWIN;
    expect(text).toContain(`${path.split('/').at(-1)} was already in the queue and takes the place of two.dem`);
    expect(details).toHaveLength(2);
    expect(q.demos).not.toContain(original);
    expect(q.demos.filter((d) => d === twin)).toHaveLength(1);
    expect(twin.path).toBe(path);
    expect(twin.streaks.map((s) => [s.curation, s.clipName])).toEqual([['Skip', undefined], [undefined, 'mine']]);
    expect(q.takes).toEqual({ own: [`${path}#3#9000#9300`], old: [`${path}#3#9000#9300`] });
  });

  it('Cancel at that question keeps both rows and their marks, and takes out what the scan added', async () => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const twin = row(TWIN, [highlight({ curation: 'Keep' })]);
    const q = queueOf([original, twin], { copyOf: new Map([[copyPath, twin]]) });
    confirmInTurn.mockResolvedValueOnce(false);
    await start(q, original);
    expect(q.demos).toEqual([original, twin]);
    expect([original, twin].map((d) => d.streaks[0].curation)).toEqual(['Skip', 'Keep']);
    expect(showToast).toHaveBeenLastCalledWith(STRINGS.COVERED_DEMOS.marksCancelled('two.dem'), 'warning', 10000);
  });

  it('keeps the original with its work when the queued copy leaves the queue meanwhile, and says so', async () => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const twin = row(TWIN, [highlight({ curation: 'Keep' })]);
    const q = queueOf([original, twin], {
      copyOf: new Map([[copyPath, twin]]), during: (queue) => { queue.demos = queue.demos.filter((d) => d !== twin); },
    });
    await start(q, original);
    expect(q.demos).toEqual([original]);
    expect(original.streaks[0].curation).toBe('Skip');
    expect(showToast).toHaveBeenLastCalledWith(`two.dem stays in the queue: ${copyPath.split('/').at(-1)} is an identical copy of anzio.dem, which is no longer in the queue, so nothing was put in its place. To finish, press ${copyPath === REPAIRED ? 'Add its repair' : 'Add its maps'} on its row.`, 'warning', 10000);
  });

  it("keeps the original when the queued copy's own file is missing and stays the one used, and swaps once the new file is", async () => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const twin = Object.assign(row(TWIN, [highlight()]), { missing: true });
    const q = queueOf([original, twin], { copyOf: new Map([[copyPath, twin]]) });
    await start(q, original);
    expect(q.demos).toEqual([original, twin]);
    expect(twin.streaks[0].curation).toBeUndefined();
    const button = copyPath === REPAIRED ? 'Add its repair' : 'Add its maps';
    expect(showToast).toHaveBeenLastCalledWith(`two.dem stays in the queue: ${copyPath.split('/').at(-1)} is an identical copy of anzio.dem, whose own file is missing, so nothing was put in its place. To finish, press ${button} on its row and choose Use these files.`, 'warning', 10000);
    themedConfirm.mockResolvedValue(true);
    await start(q, original);
    expect(q.demos).not.toContain(original);
    expect(twin).toMatchObject({ path: copyPath, missing: false });
    expect(twin.streaks[0].curation).toBe('Skip');
  });

  it('names the folders of a queued copy that has the new demo\'s own name, in the question, the log and the toast', async () => {
    const name = copyPath.split('/').at(-1);
    const [here, there] = [`${name} (C:/demos)`, `${name} (D:/usb)`];
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const twin = row(`D:/usb/${name}`, [highlight({ curation: 'Keep' })]);
    let leaves = true;
    const q = queueOf([original, twin], {
      copyOf: new Map([[copyPath, twin]]), during: (queue) => { if (leaves) queue.demos = queue.demos.filter((d) => d !== twin); },
    });
    await start(q, original);
    expect(showToast).toHaveBeenLastCalledWith(expect.stringContaining(`${here} is an identical copy of ${there}, which is no longer in the queue`), 'warning', 10000);
    leaves = false;
    q.demos = [original, twin];
    confirmInTurn.mockResolvedValueOnce('queued');
    await start(q, original);
    // The two it asks about have names of their own.
    expect(confirmInTurn.mock.calls[0][1].details[0].secondary).toEqual([`${name}: Review: Keep`, 'two.dem: Review: Skip']);
    expect(lines()).toContain(`[queue] two.dem: ${there}, in the queue already, is identical to ${here} and stands for it`);
  });

  it('puts the work on the row a rescan of the queued copy made while its question was open', async () => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const twin = row(TWIN, [highlight({ curation: 'Keep' })]);
    const rescanned = row(TWIN, [highlight({ curation: 'Keep' })]);
    const q = queueOf([original, twin], { copyOf: new Map([[copyPath, twin]]) });
    confirmInTurn.mockImplementationOnce(async (_text, _options, { stillWanted }) => {
      q.demos[q.demos.indexOf(twin)] = rescanned;
      expect(stillWanted()).toBe(true);
      return 'original';
    });
    await start(q, original);
    expect(q.demos).toContain(rescanned);
    expect(q.demos).not.toContain(original);
    expect(rescanned.streaks[0].curation).toBe('Skip');
  });

  it('never lets the original itself stand for its new demo', async () => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const q = queueOf([original], { copyOf: new Map([[copyPath, original]]) });
    await start(q, original);
    expect(q.demos).toEqual([original]);
    expect(original.streaks[0].curation).toBe('Skip');
    expect(showToast).toHaveBeenLastCalledWith(expect.stringContaining('is an identical copy of two.dem itself'), 'warning', 10000);
  });
});

describe('a queued identical copy beside the other pieces (#2444)', () => {
  const original = () => row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
  const add = (q, demo) => WAYS[1][2](q, demo);

  it('one deleted piece still keeps the original, and names only that file as gone', async () => {
    const [two, twin] = [original(), row(TWIN, [highlight()])];
    const q = queueOf([two, twin], { copyOf: new Map([[PIECES[0], twin]]), gone: [PIECES[1]] });
    expect(await add(q, two)).toBe(false);
    expect(q.demos).toEqual([two, twin]);
    expect(twin.streaks[0].curation).toBeUndefined();
    expect(showToast).toHaveBeenLastCalledWith(STRINGS.MAIN.queueKeptMissing('two.dem', 'Add its maps', ['two_split2_flash.dem']), 'warning', 10000);
  });

  it('one question covers a first piece queued as that file and a second queued as a copy', async () => {
    const [two, first, twin] = [original(), row(PIECES[0], [highlight({ curation: 'Keep' })]), row('D:/usb/flash.dem', [highlight({ curation: 'Maybe' })])];
    const q = queueOf([two, first, twin], { copyOf: new Map([[PIECES[1], twin]]) });
    confirmInTurn.mockResolvedValueOnce('original');
    expect(await add(q, two)).toBe(true);
    expect(confirmInTurn).toHaveBeenCalledTimes(1);
    expect(q.demos).toEqual([first, twin]);
    expect([first, twin].map((d) => d.streaks[0].curation)).toEqual(['Skip', 'Maybe']);
  });

  it("gives the reason for a first map left out as short, and leaves the later map's copy alone", async () => {
    const [two, twin] = [original(), row('D:/usb/flash.dem', [highlight({ curation: 'Maybe' })])];
    const q = queueOf([two, twin], { copyOf: new Map([[PIECES[1], twin]]) });
    splitDemoAuto.mockResolvedValueOnce({ written: written().slice(1), left_out: [{ index: 0, map: 'dod_anzio', seconds: 20 }], cancelled: false });
    expect(await q.split.splitQueuedDemo(two)).toBe(true);
    expect(q.demos).toEqual([twin]);
    expect(twin.streaks[0].curation).toBe('Maybe');
    expect(lines()).toContainEqual(expect.stringMatching(/NOT KEPT .*: its map was not written as a demo of its own \(shorter than a minute\)\. Review: Skip$/));
  });

  it('a copy that is another demo still being repaired takes the work, and hands it on with its own row', async () => {
    const [two, single] = [original(), row(TWIN, [highlight()])];
    const q = queueOf([two, single], { copyOf: new Map([[PIECES[0], single]]) });
    let finish;
    repairDemo.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    const repairing = q.repair.repairQueuedDemo(single);
    expect(await add(q, two)).toBe(true);
    expect(single.streaks[0].curation).toBe('Skip');
    finish({ verdict: 'repaired', written: 'D:/usb/anzio_repaired.dem', holes: [], percent_kept: 99 });
    const copy = await repairing;
    expect(copy.path).toBe('D:/usb/anzio_repaired.dem');
    expect(copy.streaks[0].curation).toBe('Skip');
    expect(q.demos).not.toContain(single);
  });
});

describe("the place in the original's demo group (#2444)", () => {
  it.each([['Repair & Split', PIECES[0], WAYS[2][2]], ['Repair', REPAIRED, WAYS[3][2]]])('%s gives it to the queued copy, and back on Cancel', async (_, copyPath, start) => {
    const original = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const twin = row(TWIN, [highlight({ curation: 'Keep' })]);
    const q = queueOf([original, twin], { copyOf: new Map([[copyPath, twin]]) });
    confirmInTurn.mockResolvedValueOnce(false);
    await start(q, original);
    // With other pieces scanned in, it was given in the scan's turn already.
    expect(q.groups).toEqual(copyPath === PIECES[0] ? [['two.dem', 'anzio.dem'], ['anzio.dem', 'two.dem']] : []);
    q.groups.length = 0;
    confirmInTurn.mockResolvedValueOnce('queued');
    await start(q, original);
    expect(q.groups).toEqual([['two.dem', 'anzio.dem']]);
    expect(q.demos).toContain(twin);
  });
});

// Two demos can hold the same map: the second one's piece is an identical copy
// of the row the first one's scan has just added, while the first still waits.
describe("a copy that is another swap's new row (#2444)", () => {
  const OTHER = 'E:/more/three.dem';
  const OTHER_PIECE = 'E:/more/three_split1_anzio.dem';

  function twoSwaps(answers) {
    const two = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const three = row(OTHER, [highlight({ curation: 'Keep' })]);
    const flash = row('D:/usb/flash.dem');
    const copyOf = new Map([[PIECES[1], flash]]);
    const q = queueOf([two, three, flash], { copyOf });
    let answerSwitch;
    themedConfirm.mockImplementationOnce(() => new Promise((resolve) => { answerSwitch = resolve; }));
    const first = q.split.addSplitPieces(two, PIECES.map((p) => p.split('/').at(-1)));
    const shared = q.demos.at(-1);
    expect(shared.path).toBe(PIECES[0]);
    copyOf.set(OTHER_PIECE, shared);
    confirmInTurn.mockImplementation(async () => answers.shift());
    return { q, two, three, shared, first, second: () => q.split.addSplitPieces(three, ['three_split1_anzio.dem']), answer: (ok) => answerSwitch(ok) };
  }

  it('ending first, the second keeps its work on that row, and the first asks instead of writing over it', async () => {
    const t = twoSwaps(['queued']);
    const second = t.second();
    // One copies question is open for both; its answer ends both scans at once.
    t.answer(false);
    expect(await Promise.all([t.first, second])).toEqual([true, true]);
    expect(t.q.demos).toContain(t.shared);
    expect(t.q.demos).not.toContain(t.two);
    expect(t.q.demos).not.toContain(t.three);
    expect(confirmInTurn).toHaveBeenCalledTimes(1);
  });

  it('a Cancel of the first leaves in a row that took the work of the second', async () => {
    const two = row('C:/demos/two.dem', [highlight({ curation: 'Skip' })]);
    const three = row(OTHER, [highlight({ curation: 'Keep' })]);
    const copyOf = new Map();
    let finishFirst;
    let first = true;
    const q = queueOf([two, three], {
      copyOf,
      during: () => (first ? new Promise((resolve) => { first = false; finishFirst = resolve; }) : null),
    });
    const adding = q.split.addSplitPieces(two, PIECES.map((p) => p.split('/').at(-1)));
    await vi.waitFor(() => expect(finishFirst).toBeTruthy());
    const shared = q.demos.find((d) => d.path === PIECES[0]);
    copyOf.set(OTHER_PIECE, shared);
    expect(await q.split.addSplitPieces(three, ['three_split1_anzio.dem'])).toBe(true);
    expect(shared.streaks[0].curation).toBe('Keep');
    confirmInTurn.mockResolvedValueOnce(false);
    finishFirst();
    await adding;
    expect(confirmInTurn).toHaveBeenCalledTimes(1);
    expect(q.demos).toEqual([two, shared]);
    expect([two, shared].map((d) => d.streaks[0].curation)).toEqual(['Skip', 'Keep']);
  });
});
