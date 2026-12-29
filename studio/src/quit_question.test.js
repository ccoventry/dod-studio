import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ getRenderJobs: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(), dismissThemedConfirm: vi.fn(), wouldStayUnanswered: () => false }));

import { confirmRunningWork, countRendering, QUIT_WAY, workItems } from './quit_question.js';
import { holdWork, isEnding, resetRunningWork, runningWork, watchWork } from './running_work.js';
import { WORK_KINDS } from './work_commands.js';
import { STRINGS } from './strings.js';

const Q = STRINGS.QUIT;
const SECOND = 1000;

beforeEach(resetRunningWork);

/** A question whose dialogs are answered in turn by `answers`; one with no
 *  answer left stays open. Time passes only as fast as the test's own ticks. */
function ask(way, { answers = [true], jobs = [], goAnywayAfterMs = 10 * SECOND, ...more } = {}) {
  const shown = [];
  const queue = [...answers];
  const log = vi.fn();
  // The waiting box has no answer, so it stays open until it is dismissed.
  let waiting = false;
  const dismiss = vi.fn(() => { waiting = false; });
  let clock = 0;
  const done = confirmRunningWork(way, {
    fetchJobs: async () => jobs,
    confirm: (message, options) => {
      shown.push({ message, ...options });
      waiting = !!options.hideConfirm;
      if (options.hideConfirm || queue.length === 0) return new Promise(() => {});
      return Promise.resolve(queue.shift());
    },
    dismiss,
    staysUnanswered: () => waiting,
    wait: (ms) => {
      clock += ms;
      // The offer to go anyway comes after every short look that settles things.
      return new Promise((resolve) => { setTimeout(resolve, ms >= SECOND ? 30 : 0); });
    },
    now: () => clock,
    goAnywayAfterMs,
    log,
    ...more,
  });
  return { done, shown, log, dismiss };
}

const linesOf = (dialog) => dialog.details.map(({ primary }) => primary);

describe('the question before Studio ends', () => {
  it('asks nothing when nothing runs, and lets nothing start from then on', async () => {
    const { done, shown } = ask(QUIT_WAY.CLOSE);
    expect(await done).toBe(true);
    expect(shown).toEqual([]);
    expect(isEnding()).toBe(true);
  });

  it('names everything running in one window, for each way out', async () => {
    holdWork('split', { name: 'one.dem' });
    holdWork('hdBuild');
    for (const way of Object.values(QUIT_WAY)) {
      const { done, shown } = ask(way, { answers: [false], jobs: [{ status: 'Rendering' }, { status: 'Rendering' }, { status: 'Queued' }] });
      expect(await done).toBe(false);
      expect(shown).toHaveLength(1);
      expect(linesOf(shown[0])).toEqual(['2 renders', 'Split Maps: one.dem', 'Building HD textures']);
      expect(shown[0]).toMatchObject({ message: Q.WAYS[way].message.stops, confirmLabel: Q.WAYS[way].goButton.stops, cancelLabel: Q.WAYS[way].STAY_BUTTON, destructive: true });
    }
    expect(Q.WAYS.install.STAY_BUTTON).toBe('Install later');
  });

  // Each kind of work, on every way out: asked about, and never stopped on a no.
  it.each(Object.keys(WORK_KINDS).filter((kind) => kind !== 'render'))('asks about %s before closing, installing and restarting, and leaves it alone on a no', async (kind) => {
    const stop = vi.fn();
    watchWork(kind, () => true, stop);
    for (const way of Object.values(QUIT_WAY)) {
      const { done, shown } = ask(way, { answers: [false] });
      expect(await done).toBe(false);
      expect(shown[0].details[0].secondary).toBe(Q.WORK[kind].after);
    }
    expect(stop).not.toHaveBeenCalled();
    expect(isEnding()).toBe(false);
  });

  it('on a yes stops the work, waits for it, and goes on once it has ended', async () => {
    const end = holdWork('repair', { stop: vi.fn(async () => { setTimeout(end, 5); }) });
    const { stop } = runningWork()[0];
    const { done, shown, dismiss } = ask(QUIT_WAY.INSTALL);
    expect(await done).toBe(true);
    expect(stop).toHaveBeenCalledTimes(1);
    expect(runningWork()).toEqual([]);
    expect(shown[1]).toMatchObject({ message: Q.WAYS.install.WAITING, hideConfirm: true, hideCancel: true });
    expect(dismiss).toHaveBeenCalled();
    expect(isEnding()).toBe(true);
  });

  it('waits for work that must finish, and its yes is not red', async () => {
    const end = holdWork('rename');
    setTimeout(end, 5);
    const { done, shown } = ask(QUIT_WAY.CLOSE);
    expect(await done).toBe(true);
    expect(shown[0]).toMatchObject({ confirmLabel: 'Finish and close', destructive: false });
  });

  it('says "without saving" when only typed text would go', async () => {
    watchWork('reportText', () => true);
    const { done, shown } = ask(QUIT_WAY.CLOSE);
    expect(await done).toBe(true);
    expect(shown).toHaveLength(1);
    expect(shown[0]).toMatchObject({ title: 'Not saved yet', confirmLabel: 'Close without saving' });
  });

  it('offers to go anyway when the work takes long to end, naming what is left', async () => {
    holdWork('blender', { stop: vi.fn() });
    const { done, shown } = ask(QUIT_WAY.CLOSE, { answers: [true, true] });
    expect(await done).toBe(true);
    expect(linesOf(shown[2])).toEqual(['Blender']);
    expect(shown[2]).toMatchObject({ confirmLabel: 'Close anyway', cancelLabel: 'Keep Studio open', destructive: true });
  });

  it('stays open after all when the user would rather wait', async () => {
    holdWork('blender', { stop: vi.fn() });
    const { done } = ask(QUIT_WAY.CLOSE, { answers: [true, false] });
    expect(await done).toBe(false);
    expect(isEnding()).toBe(false);
  });

  it('takes the offer down when the work ends under it', async () => {
    const end = holdWork('blender', { stop: vi.fn() });
    setTimeout(end, 60);
    const { done, dismiss } = ask(QUIT_WAY.CLOSE, { answers: [true] });
    expect(await done).toBe(true);
    expect(dismiss).toHaveBeenCalledWith(false);
  });

  it('asks again about work that began after the question, and stops none of it before', async () => {
    const stopAudit = vi.fn();
    const end = holdWork('repair', { stop: () => {
      end();
      watchWork('audit', () => stopAudit.mock.calls.length === 0, stopAudit);
    } });
    const { done, shown } = ask(QUIT_WAY.CLOSE, { answers: [true, false] });
    expect(await done).toBe(false);
    expect(linesOf(shown.at(-1))).toEqual(['Demo Auditor scan']);
    expect(stopAudit).not.toHaveBeenCalled();
  });

  it("lets a queue Split's own scan finish, so the demo's marks reach its pieces", async () => {
    const endSplit = holdWork('split');
    const stopScan = vi.fn();
    const endScan = holdWork('scan', { stop: stopScan });
    setTimeout(() => { endScan(); endSplit(); }, 5);
    const { done } = ask(QUIT_WAY.CLOSE);
    expect(await done).toBe(true);
    expect(stopScan).not.toHaveBeenCalled();
  });

  it('answers a question already open with no, and reads the list again before it asks', async () => {
    const end = holdWork('captureStart');
    let open = true;
    const dismiss = vi.fn(() => { open = false; end(); });
    const { done, shown } = ask(QUIT_WAY.CLOSE, { staysUnanswered: () => open, dismiss });
    expect(await done).toBe(true);
    expect(dismiss).toHaveBeenCalledWith(false);
    expect(shown).toEqual([]);
  });

  it('answers no to a second press while it asks, and shows nothing over the first', async () => {
    holdWork('audit', { stop: vi.fn() });
    const first = ask(QUIT_WAY.INSTALL, { answers: [] });
    const second = ask(QUIT_WAY.CLOSE);
    expect(await second.done).toBe(false);
    expect(second.shown).toEqual([]);
    expect(first.shown.length).toBeLessThanOrEqual(1);
  });
});

describe('the question\'s list', () => {
  it('counts only the renders rendering now, and none when the list could not be read', () => {
    expect(countRendering([{ status: 'Rendering' }, { status: 'Queued' }, { status: 'Finished' }, { status: 'Rendering' }])).toBe(2);
    expect(countRendering(null)).toBe(0);
  });

  it('has one line per kind, its files once each, in the order of the kinds', () => {
    const items = workItems([
      { kind: 'mapDownload', name: 'dod_anzio' }, { kind: 'split', name: 'a.dem' }, { kind: 'split', name: 'a.dem' },
      { kind: 'split', name: 'b.dem' }, { kind: 'split', name: 'c.dem' },
    ]);
    expect(items.map(Q.itemLine)).toEqual(['Split Maps: a.dem and 2 more', 'Downloading maps: dod_anzio']);
  });

  it('leaves out the finish step while its renders are listed, and the scan of a session rescan', () => {
    expect(workItems([{ kind: 'finish', name: null }], 1).map(({ kind }) => kind)).toEqual(['render']);
    expect(workItems([{ kind: 'finish', name: null }]).map(({ kind }) => kind)).toEqual(['finish']);
    expect(workItems([{ kind: 'rescanRecent', name: null }, { kind: 'scan', name: null }]).map(({ kind }) => kind)).toEqual(['rescanRecent']);
  });
});
