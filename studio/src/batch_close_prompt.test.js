import { describe, it, expect, vi, beforeEach } from 'vitest';

// The themed dialog, stood in for: a question answers with the next of
// `answers` (`{ pick: label }` clicks the choice with that label); a wait (no
// confirm button) stays open until the code dismisses it, or answers Keep
// Studio open at once with `keepOpenDuringWait`.
const dialog = vi.hoisted(() => ({ answers: [], calls: [], pending: null, keepOpenDuringWait: false }));
vi.mock('./themed_confirm.js', () => ({
  themedConfirm: vi.fn((message, opts) => new Promise((resolve) => {
    dialog.calls.push({ message, opts });
    if (opts.hideConfirm) {
      dialog.pending = resolve;
      if (dialog.keepOpenDuringWait) resolve(false);
      return;
    }
    const answer = dialog.answers.shift();
    resolve(answer?.pick ? opts.choices.find((c) => c.label === answer.pick)?.id : answer);
  })),
  dismissThemedConfirm: vi.fn((result) => {
    dialog.pending?.(result);
    dialog.pending = null;
  }),
  setThemedConfirmMessage: vi.fn(),
}));
vi.mock('./ipc_bridge.js', () => ({ waitForBatchStart: vi.fn(), cancelCaptureBatch: vi.fn(), logFrontendEvent: vi.fn() }));
import { logFrontendEvent } from './ipc_bridge.js';

const toast = vi.hoisted(() => ({ showToast: vi.fn() }));
vi.mock('./toast.js', () => toast);

import { confirmCloseDuringBatch, resetBatchClosePrompt, START_WAIT_MS, CANCEL_WAIT_MS } from './batch_close_prompt.js';
import { STRINGS } from './strings.js';

const s = STRINGS.BATCH_CLOSE_MODAL;

/** A running batch whose start answers `states` in turn (the first for the
 *  look without waiting, the second after the wait). */
function batch(states, { cancelStops = true } = {}) {
  let running = true;
  const waitForStart = vi.fn(async () => {
    const next = states.shift();
    if (next instanceof Error) throw next;
    return next === undefined ? new Promise(() => {}) : next;
  });
  const cancelBatch = vi.fn(async () => { if (cancelStops) running = false; });
  // Its take check has marked its clips by the time it stops.
  const whenSettled = vi.fn(async () => {});
  return {
    waitForStart,
    cancelBatch,
    whenSettled,
    args: { isRunning: () => running, waitForStart, cancelBatch, whenSettled, batchId: () => 1 },
    stop: () => { running = false; },
  };
}

const titles = () => dialog.calls.map((c) => c.opts.title);
/** Clicks the choice labelled `label`. */
const pick = (label) => ({ pick: label });

describe('closing Studio during a batch (#545)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetBatchClosePrompt();
    dialog.answers = [];
    dialog.calls = [];
    dialog.pending = null;
    dialog.keepOpenDuringWait = false;
  });

  it('closes without asking when no batch is running', async () => {
    const b = batch([]);
    const ok = await confirmCloseDuringBatch({ ...b.args, isRunning: () => false });
    expect(ok).toBe(true);
    expect(dialog.calls).toEqual([]);
    expect(b.waitForStart).not.toHaveBeenCalled();
  });

  it('asks while a started batch runs, and Keep Studio open keeps it open', async () => {
    dialog.answers = [false];
    const b = batch(['sent']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(dialog.calls).toHaveLength(1);
    expect(dialog.calls[0].message).toBe(s.MESSAGE);
    expect(dialog.calls[0].opts.cancelLabel).toBe(s.KEEP_OPEN_BUTTON);
    expect(b.cancelBatch).not.toHaveBeenCalled();
  });

  it('asks a running batch with Keep Studio open, a red Cancel batch and close, and an accent Close, keep capturing (#1981)', async () => {
    dialog.answers = [false];
    await confirmCloseDuringBatch(batch(['sent']).args);
    const { opts } = dialog.calls[0];
    expect(opts.choices.map((c) => c.label)).toEqual([s.CANCEL_AND_CLOSE_BUTTON, s.CLOSE_BUTTON]);
    expect(opts.choices.map((c) => !!c.destructive)).toEqual([true, false]);
    expect(opts.choices.map((c) => !!c.primary)).toEqual([false, true]);
    // No confirm button, nor one focused: Enter and Esc never pick the red one.
    expect(opts.confirmLabel).toBeUndefined();
    expect(opts.focusConfirm).toBeFalsy();
    expect(opts.destructive).toBeFalsy();
  });

  it('the question no longer sends the user to Cancel Batch first, and says what a cancel keeps (#1981)', () => {
    expect(s.MESSAGE).not.toContain('Cancel Batch first');
    expect(s.MESSAGE).toContain('clips already captured');
    expect(s.MESSAGE).toContain('cuts short the clip being captured now');
  });

  it('Close, keep capturing closes and leaves the batch running (#1981)', async () => {
    dialog.answers = [pick(s.CLOSE_BUTTON)];
    const b = batch(['sent']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(b.cancelBatch).not.toHaveBeenCalled();
    expect(titles()).toEqual([s.TITLE]);
  });

  it('Cancel batch and close cancels a running batch, waits for it to stop, then closes (#1981)', async () => {
    dialog.answers = [pick(s.CANCEL_AND_CLOSE_BUTTON)];
    const b = batch(['sent']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(b.cancelBatch).toHaveBeenCalledTimes(1);
    expect(titles()).toEqual([s.TITLE, s.WAIT_TITLE]);
    expect(dialog.calls[1].message).toBe(s.CANCELLING);
    expect(logFrontendEvent).toHaveBeenCalledWith(s.CANCEL_RUNNING_AND_CLOSE_LOG);
  });

  it('after Cancel Batch it asks nothing, and closes once the cancelled batch has ended and its clips are marked', async () => {
    vi.useFakeTimers();
    try {
      const b = batch(['sent']);
      let closed = null;
      confirmCloseDuringBatch({ ...b.args, isCancelled: () => true }).then((ok) => { closed = ok; });
      await vi.advanceTimersByTimeAsync(2000);
      expect(closed).toBe(null);
      expect(titles()).toEqual([s.WAIT_TITLE]);
      b.stop();
      await vi.advanceTimersByTimeAsync(200);
      expect(closed).toBe(true);
      expect(b.cancelBatch).not.toHaveBeenCalled();
      expect(b.whenSettled).toHaveBeenCalledWith(1, CANCEL_WAIT_MS);
      expect(logFrontendEvent).toHaveBeenCalledWith(s.WAITING_FOR_CANCEL_LOG);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a cancelled batch that does not end keeps Studio open, and an OBS one says OBS may still be recording', async () => {
    vi.useFakeTimers();
    try {
      const b = batch(['needs_studio']);
      const pending = confirmCloseDuringBatch({ ...b.args, isCancelled: () => true });
      await vi.advanceTimersByTimeAsync(CANCEL_WAIT_MS + 200);
      expect(await pending).toBe(false);
      expect(toast.showToast).toHaveBeenCalledWith(s.cancelTimedOutObs(CANCEL_WAIT_MS / 1000), 'error', 0, { sticky: true });
    } finally {
      vi.useRealTimers();
    }
  });

  it('Cancel batch and close waits for the take check to mark the clips before it closes (#1981 review)', async () => {
    vi.useFakeTimers();
    try {
      dialog.answers = [pick(s.CANCEL_AND_CLOSE_BUTTON)];
      const b = batch(['sent']);
      // It stops at the cancel; its take check's result lands 300 ms later.
      let checked = false;
      b.args.whenSettled = vi.fn(() => new Promise((resolve) => {
        setTimeout(() => { checked = true; resolve(); }, 300);
      }));
      let closed = null;
      const pending = confirmCloseDuringBatch(b.args).then((ok) => { closed = ok; });
      await vi.advanceTimersByTimeAsync(250);
      expect(closed).toBe(null);
      expect(checked).toBe(false);
      await vi.advanceTimersByTimeAsync(100);
      await pending;
      expect(checked).toBe(true);
      expect(closed).toBe(true);
      expect(b.args.whenSettled).toHaveBeenCalledWith(1, CANCEL_WAIT_MS);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a cancel that leaves the batch running waits for no take check (#1981 review)', async () => {
    vi.useFakeTimers();
    try {
      dialog.answers = [pick(s.CANCEL_AND_CLOSE_BUTTON)];
      const b = batch(['sent'], { cancelStops: false });
      let settled = false;
      const pending = confirmCloseDuringBatch(b.args);
      pending.then(() => { settled = true; });
      for (let i = 0; i < 400 && !settled; i += 1) await vi.advanceTimersByTimeAsync(100);
      expect(await pending).toBe(false);
      expect(b.whenSettled).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it('a refused cancel of a running batch keeps Studio open, and the next close quits (#1981)', async () => {
    dialog.answers = [pick(s.CANCEL_AND_CLOSE_BUTTON)];
    const b = batch(['sent'], { cancelStops: false });
    b.args.cancelBatch = vi.fn(async () => { throw new Error('pipe closed'); });
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(toast.showToast).toHaveBeenCalledWith(s.cancelFailed(new Error('pipe closed')), 'error', 0, { sticky: true });
    dialog.calls = [];
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(dialog.calls).toEqual([]);
  });

  it('an OBS batch is only offered the cancel: it cannot capture without Studio (#1981)', async () => {
    dialog.answers = [true];
    const b = batch(['needs_studio']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(titles()).toEqual([s.TITLE, s.WAIT_TITLE]);
    const { message, opts } = dialog.calls[0];
    expect(message).toBe(s.OBS_MESSAGE);
    expect(opts.choices).toBeUndefined();
    expect(opts.confirmLabel).toBe(s.CANCEL_AND_CLOSE_BUTTON);
    expect(opts.destructive).toBe(true);
    expect(b.cancelBatch).toHaveBeenCalledTimes(1);
  });

  it('an OBS batch is asked at once, with no wait for its start (#1981 review)', async () => {
    dialog.answers = [false];
    const b = batch(['needs_studio']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(b.waitForStart.mock.calls).toEqual([[0]]);
    expect(titles()).toEqual([s.TITLE]);
  });

  it('a refused OBS cancel says OBS may still be recording (#1981 review)', async () => {
    dialog.answers = [true];
    const b = batch(['needs_studio'], { cancelStops: false });
    b.args.cancelBatch = vi.fn(async () => { throw new Error('pipe closed'); });
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(toast.showToast).toHaveBeenCalledWith(s.cancelFailedObs(new Error('pipe closed')), 'error', 0, { sticky: true });
    expect(s.cancelFailedObs('x')).toContain('OBS may still be recording');
  });

  it('an OBS cancel that does not stop the batch in time says OBS may still be recording (#1981 review)', async () => {
    vi.useFakeTimers();
    try {
      dialog.answers = [true];
      const b = batch(['needs_studio'], { cancelStops: false });
      let settled = false;
      const pending = confirmCloseDuringBatch(b.args);
      pending.then(() => { settled = true; });
      for (let i = 0; i < 400 && !settled; i += 1) await vi.advanceTimersByTimeAsync(100);
      expect(await pending).toBe(false);
      expect(toast.showToast).toHaveBeenCalledWith(s.cancelTimedOutObs(CANCEL_WAIT_MS / 1000), 'error', 0, { sticky: true });
      expect(s.cancelTimedOutObs(15)).toContain('OBS may still be recording');
    } finally {
      vi.useRealTimers();
    }
  });

  it('Keep Studio open on an OBS batch cancels nothing (#1981)', async () => {
    dialog.answers = [false];
    const b = batch(['needs_studio']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(b.cancelBatch).not.toHaveBeenCalled();
  });

  it('a batch started from the launch line needs no wait either', async () => {
    dialog.answers = [pick(s.CLOSE_BUTTON)];
    const b = batch(['not_needed']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(titles()).toEqual([s.TITLE]);
    expect(b.waitForStart).toHaveBeenCalledTimes(1);
  });

  it('waits for a start still on its way, then asks as for a running batch', async () => {
    dialog.answers = [pick(s.CLOSE_BUTTON)];
    const b = batch(['pending', 'sent']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(b.waitForStart.mock.calls).toEqual([[0], [START_WAIT_MS]]);
    expect(titles()).toEqual([s.WAIT_TITLE, s.TITLE]);
    expect(dialog.calls[0].opts.hideConfirm).toBe(true);
    expect(dialog.calls[0].message).toBe(s.starting(START_WAIT_MS / 1000));
    expect(b.cancelBatch).not.toHaveBeenCalled();
  });

  it('Keep Studio open during the wait keeps it open and asks nothing more', async () => {
    dialog.keepOpenDuringWait = true;
    const b = batch(['pending']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(titles()).toEqual([s.WAIT_TITLE]);
    expect(b.cancelBatch).not.toHaveBeenCalled();
  });

  it('a start that never reaches the game: says so, and closing cancels the batch', async () => {
    dialog.answers = [true];
    const b = batch(['pending', 'pending']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(titles()).toEqual([s.WAIT_TITLE, s.NOT_STARTED_TITLE, s.WAIT_TITLE]);
    expect(dialog.calls[1].message).toBe(s.NOT_STARTED_MESSAGE);
    expect(dialog.calls[1].opts.confirmLabel).toBe(s.CANCEL_AND_CLOSE_BUTTON);
    expect(dialog.calls[1].opts.destructive).toBe(true);
    expect(dialog.calls[2].message).toBe(s.CANCELLING);
    expect(dialog.calls[2].opts.hideCancel).toBe(true);
    expect(b.cancelBatch).toHaveBeenCalledTimes(1);
  });

  /** A not-started batch whose close was answered Cancel batch and close,
   *  with a cancel that `cancelBatch` decides. */
  function failingClose(cancelBatch, id = () => 1) {
    dialog.answers = [true];
    const b = batch(['pending', 'pending']);
    let running = true;
    b.args.isRunning = () => running;
    b.stop = () => { running = false; };
    b.start = () => { running = true; };
    b.args.cancelBatch = cancelBatch;
    b.args.batchId = id;
    return b;
  }
  const refuse = () => vi.fn(async () => { throw new Error('pipe closed'); });

  it('a refused cancel keeps Studio open (#1835)', async () => {
    expect(await confirmCloseDuringBatch(failingClose(refuse()).args)).toBe(false);
  });

  it('a refused cancel shows a sticky error that says to close again (#1807, #1835)', async () => {
    await confirmCloseDuringBatch(failingClose(refuse()).args);
    expect(toast.showToast).toHaveBeenCalledWith(s.cancelFailed(new Error('pipe closed')), 'error', 0, { sticky: true });
  });

  it('a refused cancel is logged once, by what Studio did (#1835)', async () => {
    await confirmCloseDuringBatch(failingClose(refuse()).args);
    expect(logFrontendEvent).toHaveBeenCalledTimes(1);
    expect(logFrontendEvent).toHaveBeenCalledWith(s.cancelFailedLog(new Error('pipe closed')));
  });

  it('a cancel that does not stop the batch in time keeps Studio open (#1835)', async () => {
    vi.useFakeTimers();
    try {
      const pending = confirmCloseDuringBatch(failingClose(vi.fn(async () => {})).args);
      let settled = false;
      pending.then(() => { settled = true; });
      // Advance in steps: the wait's timers only start once the earlier
      // awaits have run.
      for (let i = 0; i < 400 && !settled; i += 1) await vi.advanceTimersByTimeAsync(100);
      expect(await pending).toBe(false);
      expect(toast.showToast).toHaveBeenCalledWith(s.cancelTimedOut(CANCEL_WAIT_MS / 1000), 'error', 0, { sticky: true });
      expect(logFrontendEvent).toHaveBeenCalledWith(s.cancelTimedOutLog(CANCEL_WAIT_MS / 1000));
    } finally {
      vi.useRealTimers();
    }
  });

  it('closing again after a failed cancel of the same batch quits without asking (#1835)', async () => {
    const f = failingClose(refuse());
    await confirmCloseDuringBatch(f.args);
    dialog.calls = [];
    expect(await confirmCloseDuringBatch(f.args)).toBe(true);
    expect(dialog.calls).toEqual([]);
    expect(f.args.cancelBatch).toHaveBeenCalledTimes(1);
  });

  it('quitting on the second close is logged (#1835)', async () => {
    const f = failingClose(refuse());
    await confirmCloseDuringBatch(f.args);
    logFrontendEvent.mockClear();
    await confirmCloseDuringBatch(f.args);
    expect(logFrontendEvent).toHaveBeenCalledWith(s.CLOSED_AFTER_FAILED_CANCEL_LOG);
  });

  it('the quit is for one second close: the third asks again (#1835)', async () => {
    const f = failingClose(refuse());
    await confirmCloseDuringBatch(f.args);
    await confirmCloseDuringBatch(f.args);
    dialog.answers = [false];
    dialog.calls = [];
    expect(await confirmCloseDuringBatch({ ...f.args, waitForStart: async () => 'preparing' })).toBe(false);
    expect(titles()).toEqual([s.NOT_STARTED_TITLE]);
  });

  it('a failed cancel on batch A does not let batch B quit unasked (#1835)', async () => {
    let id = 1;
    const f = failingClose(refuse(), () => id);
    await confirmCloseDuringBatch(f.args);
    // A ended, B started.
    id = 2;
    dialog.answers = [false];
    dialog.calls = [];
    expect(await confirmCloseDuringBatch({ ...f.args, waitForStart: async () => 'preparing' })).toBe(false);
    expect(titles()).toEqual([s.NOT_STARTED_TITLE]);
  });

  it('a failed cancel is forgotten once no batch runs (#1835)', async () => {
    const f = failingClose(refuse());
    await confirmCloseDuringBatch(f.args);
    expect(await confirmCloseDuringBatch({ ...f.args, isRunning: () => false })).toBe(true);
    dialog.answers = [false];
    expect(await confirmCloseDuringBatch({ ...f.args, waitForStart: async () => 'preparing' })).toBe(false);
    expect(titles()).toContain(s.NOT_STARTED_TITLE);
  });

  /** Runs `pending` while stepping the fake clock until it settles. */
  async function settle(pending, step = 100, limit = 400) {
    let settled = false;
    pending.then(() => { settled = true; });
    for (let i = 0; i < limit && !settled; i += 1) await vi.advanceTimersByTimeAsync(step);
    return pending;
  }

  it('closing again after a cancel that timed out quits without asking (#1835)', async () => {
    vi.useFakeTimers();
    try {
      const f = failingClose(vi.fn(async () => {}));
      expect(await settle(confirmCloseDuringBatch(f.args))).toBe(false);
      dialog.calls = [];
      expect(await confirmCloseDuringBatch(f.args)).toBe(true);
      expect(dialog.calls).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a cancelled batch that stops 5 s into the wait closes Studio (#1835)', async () => {
    vi.useFakeTimers();
    try {
      const f = failingClose(vi.fn(async () => {}));
      setTimeout(() => f.stop(), 5000);
      expect(await settle(confirmCloseDuringBatch(f.args))).toBe(true);
      expect(toast.showToast).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it('a refused cancel keeps Studio open even when the batch has stopped (#1835)', async () => {
    const f = failingClose(vi.fn(async () => { f.stop(); throw new Error('pipe closed'); }));
    expect(await confirmCloseDuringBatch(f.args)).toBe(false);
  });

  it('a failed cancel is forgotten when its batch stops, with no close in between (#1835)', async () => {
    vi.useFakeTimers();
    try {
      const f = failingClose(refuse());
      await confirmCloseDuringBatch(f.args);
      f.stop();
      await vi.advanceTimersByTimeAsync(1000);
      // The same serial runs again (an OBS test's batch): asked, not quit.
      f.start();
      dialog.answers = [false];
      dialog.calls = [];
      expect(await confirmCloseDuringBatch({ ...f.args, waitForStart: async () => 'preparing' })).toBe(false);
      expect(titles()).toEqual([s.NOT_STARTED_TITLE]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('the sticky toast goes when the batch stops by itself (#1835)', async () => {
    vi.useFakeTimers();
    try {
      const element = { remove: vi.fn() };
      toast.showToast.mockReturnValue(element);
      const f = failingClose(refuse());
      await confirmCloseDuringBatch(f.args);
      await vi.advanceTimersByTimeAsync(1000);
      expect(element.remove).not.toHaveBeenCalled();
      f.stop();
      await vi.advanceTimersByTimeAsync(1000);
      expect(element.remove).toHaveBeenCalledTimes(1);
      // Nothing keeps polling once the offer is gone.
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      toast.showToast.mockReset();
      vi.useRealTimers();
    }
  });

  it('quitting on the second close ends the watch (#1835)', async () => {
    vi.useFakeTimers();
    try {
      const f = failingClose(refuse());
      await confirmCloseDuringBatch(f.args);
      expect(vi.getTimerCount()).toBe(1);
      await confirmCloseDuringBatch(f.args);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('Keep Studio open at the question arms nothing (#1835)', async () => {
    dialog.answers = [false, false];
    const b = batch(['preparing', 'preparing', 'preparing']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(titles()).toEqual([s.NOT_STARTED_TITLE, s.NOT_STARTED_TITLE]);
  });

  it('a cancel that works arms nothing: the next close asks (#1835)', async () => {
    dialog.answers = [true, false];
    const b = batch(['pending', 'pending', 'preparing']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    b.args.isRunning = () => true;
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(titles().filter((x) => x === s.NOT_STARTED_TITLE)).toHaveLength(2);
  });

  it('a batch still being prepared has not started: no wait, same question', async () => {
    dialog.answers = [false];
    const b = batch(['preparing']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(titles()).toEqual([s.NOT_STARTED_TITLE]);
    expect(b.cancelBatch).not.toHaveBeenCalled();
  });

  it('a batch that ends during the wait closes without asking', async () => {
    const b = batch(['pending', 'not_running']);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(titles()).toEqual([s.WAIT_TITLE]);
  });

  it('when Studio cannot tell, it asks as before and cancels nothing', async () => {
    dialog.answers = [pick(s.CLOSE_BUTTON)];
    const b = batch([new Error('ipc down')]);
    expect(await confirmCloseDuringBatch(b.args)).toBe(true);
    expect(titles()).toEqual([s.TITLE]);
    expect(b.cancelBatch).not.toHaveBeenCalled();
  });

  it('a second close during the wait opens nothing, and the first still asks', async () => {
    dialog.answers = [pick(s.CLOSE_BUTTON)];
    let sendStart;
    const b = batch(['pending']);
    b.waitForStart.mockImplementationOnce(async () => 'pending');
    b.waitForStart.mockImplementationOnce(() => new Promise((resolve) => { sendStart = resolve; }));
    const first = confirmCloseDuringBatch(b.args);
    await vi.waitFor(() => expect(titles()).toEqual([s.WAIT_TITLE]));
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(titles()).toEqual([s.WAIT_TITLE]);
    sendStart('sent');
    expect(await first).toBe(true);
    expect(titles()).toEqual([s.WAIT_TITLE, s.TITLE]);
    // Once answered, a later close asks again.
    dialog.answers = [false];
    b.waitForStart.mockImplementationOnce(async () => 'sent');
    expect(await confirmCloseDuringBatch(b.args)).toBe(false);
    expect(titles()).toEqual([s.WAIT_TITLE, s.TITLE, s.TITLE]);
  });
});
