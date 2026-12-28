import { describe, it, expect, vi, beforeEach } from 'vitest';

// Demos on Google Drive before the game plays them (#1993): who is asked
// about, what each answer does, and which rows move to their copies.

vi.mock('./ipc_bridge.js', () => ({
  demosOnGoogleDrive: vi.fn(), localCopyRoom: vi.fn(), startLocalCopies: vi.fn(), cancelLocalCopies: vi.fn(),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { createLocalCopies, getLocalCopyFolder, setLocalCopyFolder } = await import('./local_copies.js');
const { STRINGS } = await import('./strings.js');

const S = STRINGS.LOCAL_COPIES;
const onDrive = (path) => path.startsWith('G:');
const demo = (path, more = {}) => ({ path, name: path.split('\\').pop(), file_key: `k-${path}`, streaks: [], ...more });

/** Local copies over `demos`, whose question is answered by `answer` and
 *  whose copy job ends as `report` says (all copied unless given). */
function setUp(demos, { answer = 'copy', report = null, folder = null, ...app } = {}) {
  const t = { demos, toasts: [], logged: [], asked: [], jobs: [], persist: vi.fn(async () => {}), closed: 0 };
  const copyAll = ({ demos: wanted, folder: to }) => ({
    copied: wanted.map((d) => ({ from: d.path, to: `${to}\\${d.path.split('\\').pop()}`, made: true })), failed: [], cancelled: false,
  });
  t.copies = createLocalCopies({
    getDemos: () => t.demos,
    useLocalCopies: (copies) => {
      const moved = copies.filter((c) => t.demos.includes(c.demo) && c.demo.path === c.from);
      moved.forEach((c) => { c.demo.path = c.to; });
      return moved.length;
    },
    getGame: () => ({ hlPath: 'C:\\Games\\Half-Life\\hl.exe', gameFolder: 'dod' }),
    persist: t.persist,
    io: {
      demosOnGoogleDrive: async (paths) => paths.filter(onDrive).map((path) => ({ path, bytes: 5 })),
      localCopyRoom: async () => null,
      startLocalCopies: async (job) => { t.jobs.push(job); return (report || copyAll)(job); },
      cancelLocalCopies: async () => {},
    },
    ask: async (question) => { t.asked.push(question); return { answer, folder: folder ?? question.folder }; },
    showProgress: (_count, { onCancel }) => { t.cancel = onCancel; return { update: () => {}, close: () => { t.closed += 1; } }; },
    toast: (text, type) => t.toasts.push([type, text]),
    log: (line) => t.logged.push(line),
    ...app,
  });
  return t;
}

beforeEach(() => setLocalCopyFolder(''));

describe('the question', () => {
  it('is one for all the Google Drive demos, and none when there are none', async () => {
    const t = setUp([demo('G:\\a.dem'), demo('C:\\b.dem'), demo('G:\\c.dem')]);
    expect(await t.copies.offer(t.demos)).toBe(true);
    expect(t.asked).toHaveLength(1);
    expect(t.asked[0].demos.map((d) => d.path)).toEqual(['G:\\a.dem', 'G:\\c.dem']);

    const local = setUp([demo('C:\\b.dem')]);
    expect(await local.copies.offer(local.demos)).toBe(true);
    expect(local.asked).toHaveLength(0);
  });

  it('suggests the game folder first and the folder used last after that', async () => {
    const t = setUp([demo('G:\\a.dem')], { folder: 'D:\\demos' });
    await t.copies.offer(t.demos);
    expect(t.asked[0].folder).toBe('C:\\Games\\Half-Life\\dod');
    expect(getLocalCopyFolder()).toBe('D:\\demos');
    expect(t.persist).toHaveBeenCalledTimes(1);
    t.demos = [demo('G:\\b.dem')];
    await t.copies.offer(t.demos);
    expect(t.asked[1].folder).toBe('D:\\demos');
    expect(t.persist).toHaveBeenCalledTimes(1);
  });

  it('cancelled, stops what was about to start and changes nothing', async () => {
    const t = setUp([demo('G:\\a.dem')], { answer: 'cancel', folder: 'D:\\demos' });
    expect(await t.copies.offer(t.demos)).toBe(false);
    expect(t.jobs).toHaveLength(0);
    expect(t.demos[0].path).toBe('G:\\a.dem');
    expect(getLocalCopyFolder()).toBe('');
  });

  it('answered with Play from Drive anyway, goes on and does not come back for those demos', async () => {
    const t = setUp([demo('G:\\a.dem')], { answer: 'play' });
    expect(await t.copies.offer(t.demos)).toBe(true);
    expect(await t.copies.offer(t.demos)).toBe(true);
    expect(t.asked).toHaveLength(1);
    t.demos.push(demo('G:\\b.dem'));
    await t.copies.offer(t.demos);
    expect(t.asked[1].demos.map((d) => d.path)).toEqual(['G:\\b.dem']);
  });

  it('is left out when the backend could not tell where the demos are', async () => {
    const t = setUp([demo('G:\\a.dem')]);
    const copies = createLocalCopies({
      getDemos: () => t.demos, useLocalCopies: vi.fn(), getGame: () => ({}), io: { demosOnGoogleDrive: async () => null },
      ask: () => { throw new Error('asked'); },
    });
    expect(await copies.offer(t.demos)).toBe(true);
  });
});

describe('the copy', () => {
  it('points the rows at their copies, never at a file another row uses', async () => {
    const t = setUp([demo('G:\\a.dem', { file_tail: 'e1' }), demo('C:\\b.dem')]);
    expect(await t.copies.offer(t.demos)).toBe(true);
    expect(t.jobs[0]).toMatchObject({
      folder: 'C:\\Games\\Half-Life\\dod', demos: [{ path: 'G:\\a.dem', file_key: 'k-G:\\a.dem', file_tail: 'e1', cut_off: false }], taken: ['G:\\a.dem', 'C:\\b.dem'],
    });
    expect(t.demos.map((d) => d.path)).toEqual(['C:\\Games\\Half-Life\\dod\\a.dem', 'C:\\b.dem']);
    expect(t.toasts).toEqual([['success', S.copiedToast(1, 'C:\\Games\\Half-Life\\dod')]]);
    expect(t.closed).toBe(1);
  });

  it('cancelled halfway, uses the finished copies and starts nothing', async () => {
    const t = setUp([demo('G:\\a.dem'), demo('G:\\b.dem')], {
      report: () => ({ copied: [{ from: 'G:\\a.dem', to: 'C:\\a.dem', made: true }], failed: [], cancelled: true }),
    });
    expect(await t.copies.offer(t.demos)).toBe(false);
    expect(t.demos.map((d) => d.path)).toEqual(['C:\\a.dem', 'G:\\b.dem']);
    expect(t.toasts).toEqual([['info', S.cancelledToast(1)]]);
  });

  it('with a demo that failed, says why, uses the others and starts nothing', async () => {
    const t = setUp([demo('G:\\a.dem'), demo('G:\\b.dem')], {
      report: () => ({
        copied: [{ from: 'G:\\a.dem', to: 'C:\\a.dem', made: true }], failed: [{ path: 'G:\\b.dem', why: 'the drive is full' }], cancelled: false,
      }),
    });
    expect(await t.copies.offer(t.demos)).toBe(false);
    expect(t.demos.map((d) => d.path)).toEqual(['C:\\a.dem', 'G:\\b.dem']);
    expect(t.toasts[0][0]).toBe('error');
    expect(t.toasts[0][1]).toContain('the drive is full.');
  });

  it('that failed for every demo does not suggest its folder next time', async () => {
    const t = setUp([demo('G:\\a.dem')], {
      folder: 'C:\\Windows\\Help',
      report: () => ({ copied: [], failed: [{ path: 'G:\\a.dem', why: 'Access is denied' }], cancelled: false }),
    });
    expect(await t.copies.offer(t.demos)).toBe(false);
    expect(getLocalCopyFolder()).toBe('');
    expect(t.persist).toHaveBeenCalledTimes(0);
  });

  it('that could not start is said, and its window closes', async () => {
    const t = setUp([demo('G:\\a.dem')], { report: () => { throw new Error('busy'); } });
    expect(await t.copies.offer(t.demos)).toBe(false);
    expect(t.toasts[0][1]).toContain('busy');
    expect(t.closed).toBe(1);
  });

  it('for a row that left the queue meanwhile starts nothing', async () => {
    const t = setUp([demo('G:\\a.dem')]);
    const asked = t.demos;
    const gone = t.copies.offer(asked);
    t.demos = [];
    expect(await gone).toBe(false);
    expect(t.toasts).toEqual([['warning', S.QUEUE_CHANGED]]);
  });
});

// A review's answers and a batch's takes come back under the demo's old file.
describe('a demo a review or a batch is using', () => {
  it('is not asked about and its row stays; the others are asked about', async () => {
    const t = setUp([demo('G:\\a.dem'), demo('G:\\b.dem')], { isInUse: (path) => path === 'G:\\a.dem' });
    expect(await t.copies.offer(t.demos)).toBe(true);
    expect(t.asked[0].demos.map((d) => d.path)).toEqual(['G:\\b.dem']);
    expect(t.demos[0].path).toBe('G:\\a.dem');
    expect(t.logged[0]).toBe(S.inUseLog(1));
  });

  it('since the question keeps its file, and nothing starts', async () => {
    let inUse = false;
    // A review starts while the copy runs.
    const report = () => { inUse = true; return { copied: [{ from: 'G:\\a.dem', to: 'C:\\a.dem', made: true }], failed: [], cancelled: false }; };
    const t = setUp([demo('G:\\a.dem')], { isInUse: () => inUse, report });
    const done = t.copies.offer(t.demos);
    expect(await done).toBe(false);
    expect(t.demos[0].path).toBe('G:\\a.dem');
    expect(t.toasts).toEqual([['warning', S.IN_USE_SINCE]]);
  });

  it('is asked about by the capture batch that is starting, and by nothing else meanwhile', async () => {
    const t = setUp([demo('G:\\a.dem', { streaks: [{ selected: true }] })], { answer: 'play', isHeld: () => true });
    expect(await t.copies.offer(t.demos)).toBe(true);
    expect(t.asked).toHaveLength(0);
    expect(await t.copies.batchReady(async () => true)()).toBe(true);
    expect(t.asked).toHaveLength(1);
  });
});

it('a second question while one is open asks nothing and copies nothing', async () => {
  const t = setUp([demo('G:\\a.dem')]);
  expect(await Promise.all([t.copies.offerFor('G:\\a.dem'), t.copies.offerFor('G:\\a.dem')])).toEqual([true, false]);
  expect(t.asked).toHaveLength(1);
  expect(t.jobs).toHaveLength(1);
});

it('a copy that does not stop after Cancel lets its window go, and its end changes nothing', async () => {
  let end;
  const t = setUp([demo('G:\\a.dem')], {
    stopWaitMs: 5, report: () => new Promise((resolve) => { end = resolve; }),
  });
  const done = t.copies.offer(t.demos);
  await vi.waitFor(() => expect(t.jobs).toHaveLength(1));
  t.cancel();
  expect(await done).toBe(false);
  expect(t.closed).toBe(1);
  expect(t.toasts).toEqual([['warning', S.STILL_STOPPING]]);
  end({ copied: [{ from: 'G:\\a.dem', to: 'C:\\a.dem', made: true }], failed: [], cancelled: false });
  await Promise.resolve();
  expect(t.demos[0].path).toBe('G:\\a.dem');
});

describe('before a review', () => {
  const settled = (more = {}) => async () => ({ ok: true, touched: false, dropped: new Set(), ...more });

  it('asks after the missing demos were settled, about those left, and has the list built again', async () => {
    const t = setUp([demo('G:\\a.dem'), demo('G:\\b.dem')]);
    const answer = await t.copies.thenOffer(settled({ dropped: new Set([t.demos[1]]) }))(t.demos);
    expect(t.asked[0].demos.map((d) => d.path)).toEqual(['G:\\a.dem']);
    expect(answer).toMatchObject({ ok: true, touched: true });
  });

  it('leaves the answer as it was when no row moved', async () => {
    const t = setUp([demo('G:\\a.dem')], { answer: 'play' });
    expect(await t.copies.thenOffer(settled())(t.demos)).toMatchObject({ ok: true, touched: false });
  });

  it('cancels the review when the question was cancelled', async () => {
    const t = setUp([demo('G:\\a.dem')], { answer: 'cancel' });
    expect((await t.copies.thenOffer(settled())(t.demos)).ok).toBe(false);
  });

  it('asks nothing when the game asked for the review, or the missing demos stopped it', async () => {
    const t = setUp([demo('G:\\a.dem')]);
    expect((await t.copies.thenOffer(settled())(t.demos, { fromGame: true })).ok).toBe(true);
    expect((await t.copies.thenOffer(settled({ ok: false }))(t.demos)).ok).toBe(false);
    expect(t.asked).toHaveLength(0);
  });
});

describe('before a capture batch', () => {
  const picked = { streaks: [{ selected: true }] };

  it('asks about the picked demos only', async () => {
    const t = setUp([demo('G:\\a.dem', picked), demo('G:\\b.dem')]);
    expect(await t.copies.batchReady(async () => true)()).toBe(true);
    expect(t.asked[0].demos.map((d) => d.path)).toEqual(['G:\\a.dem']);
  });

  it('stops without blaming a missing demo when it was cancelled', async () => {
    const t = setUp([demo('G:\\a.dem', picked)], { answer: 'cancel' });
    expect(await t.copies.batchReady(async () => true)()).toBeNull();
  });

  it('passes on a demo check that failed, and asks nothing', async () => {
    const t = setUp([demo('G:\\a.dem', picked)]);
    expect(await t.copies.batchReady(async () => false)()).toBe(false);
    expect(t.asked).toHaveLength(0);
  });
});

it('a highlight finds its demo by path, in any case and with either slash', async () => {
  const t = setUp([demo('G:\\My Drive\\a.dem'), demo('G:\\b.dem')], { answer: 'play' });
  await t.copies.offerFor('g:/my drive/A.dem');
  expect(t.asked[0].demos.map((d) => d.path)).toEqual(['G:\\My Drive\\a.dem']);
});
