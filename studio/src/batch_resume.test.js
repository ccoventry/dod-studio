import { describe, it, expect, vi } from 'vitest';
import { uncapturedUids, countListed, applySelectOnly, createBatchResume } from './batch_resume.js';
import { streakUid } from './take_index.js';

const streak = (player, first, last, extra = {}) => ({
  player_index: player,
  kills: [[first], [last]],
  start_tick: first,
  end_tick: last,
  ...extra,
});

const demos = () => [
  { path: 'a.dem', streaks: [streak(1, 10, 20, { selected: true }), streak(2, 30, 40), streak(3, 50, 60, { selected: true })] },
  { path: 'b.dem', streaks: [streak(1, 70, 80, { selected: true })] },
];

// A batch over a.dem's first highlight (captured), a.dem's third and b.dem's
// (one block each, neither captured).
function batch(d, extra = {}) {
  return {
    session_id: 'session_x',
    project_path: null,
    streak_uids: [streakUid('a.dem', d[0].streaks[0]), streakUid('a.dem', d[0].streaks[2]), streakUid('b.dem', d[1].streaks[0])],
    blocks: [
      { take_key: 'session_x/chain_01_b0', captured: true, source_streak_indices: [0] },
      { take_key: 'session_x/chain_01_b1', captured: false, source_streak_indices: [1] },
      { take_key: 'session_x/chain_02_b0', captured: false, source_streak_indices: [2, 5] },
    ],
    ...extra,
  };
}

const result = { captured: 1, total: 3 };

describe('uncapturedUids', () => {
  it('lists the highlights of the blocks with no take, skipping indices out of range', () => {
    const d = demos();
    expect(uncapturedUids(batch(d))).toEqual([streakUid('a.dem', d[0].streaks[2]), streakUid('b.dem', d[1].streaks[0])]);
  });

  it('is empty when every block was captured', () => {
    const d = demos();
    const b = batch(d);
    b.blocks.forEach((block) => { block.captured = true; });
    expect(uncapturedUids(b)).toEqual([]);
  });
});

describe('applySelectOnly', () => {
  it('ticks exactly the given highlights and unticks the rest', () => {
    const d = demos();
    const ticked = applySelectOnly(d, uncapturedUids(batch(d)));
    expect(ticked).toBe(2);
    expect(d[0].streaks.map((s) => s.selected)).toEqual([false, false, true]);
    expect(d[1].streaks[0].selected).toBe(true);
  });

  it('leaves a highlight marked Skip unticked, as no batch takes it', () => {
    const d = demos();
    const uids = uncapturedUids(batch(d));
    d[0].streaks[2].curation = 'Skip';
    expect(applySelectOnly(d, uids)).toBe(1);
    expect(d[0].streaks[2].selected).toBe(false);
    expect(d[1].streaks[0].selected).toBe(true);
  });

  it('counts how many of the ids the queue lists', () => {
    const d = demos();
    expect(countListed(d, uncapturedUids(batch(d)))).toBe(2);
    expect(countListed([], uncapturedUids(batch(d)))).toBe(0);
  });
});

function setup({ confirm = true, sessionPath = null, opens = true, queue = demos() } = {}) {
  const app = {
    queue,
    openProject: vi.fn(async () => opens),
    getSessionPath: () => sessionPath,
    getDemos: () => app.queue,
    onSelectionChange: vi.fn(),
    startCapture: vi.fn(async () => {}),
    isCaptureBusy: vi.fn(() => false),
    io: { confirm: vi.fn(async () => confirm), toast: vi.fn(), showHighlights: vi.fn() },
  };
  return { app, resume: createBatchResume(app) };
}

describe('createBatchResume', () => {
  it('speaks only of the clips checked now when a drive keeps the others waiting', async () => {
    for (const part of [{ unchecked: 1 }, { others_checked: true }]) {
      const { app, resume } = setup({ confirm: false });
      await resume.offer(batch(app.queue, part), { captured: 0, total: 2 });
      expect(app.io.confirm.mock.calls[0][0]).toContain('2 clips of a capture batch that ran while DoD Studio was closed were checked now: 0 on disk and marked Captured, 2 not captured.');
    }
  });

  it('on yes, opens the batch project, ticks the missing highlights and starts the batch', async () => {
    const saved = demos();
    const { app, resume } = setup({ queue: [] });
    app.openProject.mockImplementation(async () => { app.queue = saved; return true; });
    await resume.offer(batch(saved, { project_path: 'C:/projects/match.dodstudio' }), result);

    expect(app.io.confirm).toHaveBeenCalledWith(expect.stringContaining('match.dodstudio'), expect.objectContaining({ confirmLabel: 'Capture them now' }));
    expect(app.io.confirm.mock.calls[0][0]).toContain('1 of 3 clips is on disk');
    expect(app.io.confirm.mock.calls[0][0]).toContain('2 clips were not captured');
    expect(app.openProject).toHaveBeenCalledWith('C:/projects/match.dodstudio');
    expect(saved[0].streaks.map((s) => s.selected)).toEqual([false, false, true]);
    expect(app.onSelectionChange).toHaveBeenCalled();
    expect(app.startCapture).toHaveBeenCalledTimes(1);
  });

  it('captures a clip that was captured alone alone again, and no tick changes', async () => {
    const d = demos();
    const ticks = () => d.flatMap((demo) => demo.streaks.map((s) => s.selected));
    const before = ticks();
    const { app, resume } = setup({ queue: d });
    const alone = batch(d, { one_alone: true, streak_uids: [streakUid('a.dem', d[0].streaks[1])], blocks: [{ captured: false, source_streak_indices: [0] }] });
    await resume.offer(alone, { captured: 0, total: 1 });
    const [text, { confirmLabel }] = app.io.confirm.mock.calls[0];
    expect(text).toContain('just that clip. The ticks stay as they are.');
    expect(confirmLabel).toBe('Capture it now');
    expect(app.startCapture.mock.calls).toEqual([[d[0].streaks[1]]]);
    expect(ticks()).toEqual(before);

    d[0].streaks[1].curation = 'Skip';
    await resume.offer(alone, { captured: 0, total: 1 });
    expect(app.startCapture).toHaveBeenCalledTimes(1);
    expect(app.io.toast).toHaveBeenCalledWith(expect.stringContaining('marked Skip'), 'error');
  });

  it('says so when all that is left is marked Skip, and starts nothing', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d });
    [d[0].streaks[2], d[1].streaks[0]].forEach((s) => { s.curation = 'Skip'; });
    await resume.offer(batch(d), result);
    expect(app.startCapture).not.toHaveBeenCalled();
    expect(app.io.toast).toHaveBeenCalledWith(expect.stringContaining('marked Skip'), 'error');
  });

  it('waits for a dialog the user has open before asking', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d, sessionPath: 'p.dodstudio' });
    let open = 2;
    app.io.dialogOpen = () => open > 0;
    app.io.wait = vi.fn(async () => { open -= 1; });
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
    expect(app.io.wait).toHaveBeenCalledTimes(2);
    expect(app.io.confirm).toHaveBeenCalledTimes(1);
  });

  it('waits for a running batch to end before asking, and leaves the ticks until then', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d });
    let busy = 2;
    app.isCaptureBusy.mockImplementation(() => busy > 0);
    app.io.confirm.mockImplementation(async () => { expect(busy).toBe(0); return true; });
    app.io.wait = vi.fn(async () => {
      expect(d[0].streaks.map((s) => s.selected)).toEqual([true, undefined, true]);
      busy -= 1;
    });
    await resume.offer(batch(d), result);
    expect(app.io.wait).toHaveBeenCalledTimes(2);
    expect(app.io.confirm).toHaveBeenCalledTimes(1);
    expect(app.startCapture).toHaveBeenCalledTimes(1);
  });

  it('asks again after a batch that started while it asked, or while the project opened', async () => {
    for (const startsIn of ['confirm', 'openProject']) {
      const d = demos();
      let path = null;
      const { app } = setup({ queue: d });
      app.getSessionPath = () => path;
      const resume = createBatchResume(app);
      let busy = false;
      app.isCaptureBusy.mockImplementation(() => busy);
      app.openProject.mockImplementation(async (opened) => { path = opened; busy = startsIn === 'openProject'; return true; });
      app.io.confirm.mockImplementation(async () => { expect(busy).toBe(false); return true; });
      app.io.confirm.mockImplementationOnce(async () => { busy = startsIn === 'confirm'; return true; });
      app.io.wait = vi.fn(async () => {
        expect(app.io.toast).toHaveBeenCalledWith('A capture batch is running: DoD Studio asks again once it has ended.', 'info');
        expect(app.startCapture).not.toHaveBeenCalled();
        expect(d[0].streaks[0].selected).toBe(true);
        app.openProject.mockImplementation(async (opened) => { path = opened; return true; });
        busy = false;
      });
      await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
      expect(app.io.wait).toHaveBeenCalledTimes(1);
      expect(app.io.confirm).toHaveBeenCalledTimes(2);
      expect(app.openProject).toHaveBeenCalledTimes(1);
      expect(app.startCapture).toHaveBeenCalledTimes(1);
      expect(d[0].streaks[0].selected).toBe(false);
    }
  });

  it('does not reopen the project that is already open', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d, sessionPath: 'p.dodstudio' });
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
    expect(app.openProject).not.toHaveBeenCalled();
    expect(app.startCapture).toHaveBeenCalled();
  });

  it('changes nothing on Not now', async () => {
    const d = demos();
    const { app, resume } = setup({ confirm: false, queue: d });
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
    expect(app.openProject).not.toHaveBeenCalled();
    expect(d[0].streaks[0].selected).toBe(true);
    expect(app.startCapture).not.toHaveBeenCalled();
  });

  it('starts nothing when the project did not open', async () => {
    const d = demos();
    const { app, resume } = setup({ opens: false, queue: [] });
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
    expect(app.startCapture).not.toHaveBeenCalled();
  });

  it('does not ask about a batch with no project whose highlights are not in the queue', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: [] });
    await resume.offer(batch(d), result);
    expect(app.io.confirm).not.toHaveBeenCalled();
  });

  it('keeps the ticks when it can capture none of them', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d, sessionPath: 'p.dodstudio' });
    await resume.offer(batch(d, { project_path: 'p.dodstudio', streak_uids: ['gone.dem#1#1#2', 'gone.dem#1#3#4', 'gone.dem#1#5#6'] }), result);
    expect(app.startCapture).not.toHaveBeenCalled();
    expect(d[0].streaks.map((s) => s.selected)).toEqual([true, undefined, true]);
  });

  it('says how many it leaves out when only some can be captured', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d, sessionPath: 'p.dodstudio' });
    d[1].streaks[0].curation = 'Skip';
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
    expect(app.startCapture).toHaveBeenCalledTimes(1);
    expect(app.io.toast).toHaveBeenCalledWith(expect.stringContaining('1 of the 2 highlights is left out'), 'warning', 12000);
  });

  it('says so when the opened project no longer has those highlights', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: [] });
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), result);
    expect(app.io.toast).toHaveBeenCalledWith(expect.stringContaining('Could not find'), 'error');
    expect(app.startCapture).not.toHaveBeenCalled();
  });
});

describe('the question', () => {
  it('says plainly when none of the clips are on disk', async () => {
    const d = demos();
    const { app, resume } = setup({ queue: d, sessionPath: 'p.dodstudio' });
    await resume.offer(batch(d, { project_path: 'p.dodstudio' }), { captured: 0, total: 3 });
    expect(app.io.confirm.mock.calls[0][0]).toContain('none of its 3 clips are on disk');
  });
});
