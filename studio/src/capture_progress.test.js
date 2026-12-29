import { describe, it, expect, vi, afterEach } from 'vitest';
import {
  CAPTURE_SHARES, captureStepView, heldView, endLine, endKind, createCaptureProgress, completedToast, stopToast,
} from './capture_progress.js';
import { STRINGS } from './strings.js';

afterEach(() => vi.useRealTimers());

describe('captureStepView (#952)', () => {
  it('puts getting the demos ready on the first tenth of the bar', () => {
    // The first line has no count: the block slides over the whole share.
    expect(captureStepView({ stage: 'preparing', index: 0, total: 0, measured: false }))
      .toEqual({ fill: 0, slideTo: CAPTURE_SHARES.preparing[1] });
    // Reading demos again: one at a time, the current one's share slides.
    expect(captureStepView({ stage: 'reading_again', index: 1, total: 2 }))
      .toEqual({ fill: 2.5, slideTo: 5 });
    // Patching: the written percent moves the fill.
    expect(captureStepView({ stage: 'preparing', index: 2.5, total: 5, measured: true }))
      .toEqual({ fill: 7.5, slideTo: null });
    // The decal pass reports none: the block slides over that demo's share.
    expect(captureStepView({ stage: 'preparing', index: 2, total: 5, measured: false }))
      .toEqual({ fill: 7, slideTo: 8 });
    // A trimmed copy being made (#207): the block slides, the line counts.
    expect(captureStepView({ stage: 'trimming', index: 1, total: 2, measured: false }))
      .toEqual({ fill: 0, slideTo: CAPTURE_SHARES.preparing[1] });
    // A protocol-47 demo's converted copy (#1549): the same.
    expect(captureStepView({ stage: 'converting', index: 0, total: 1, measured: false }))
      .toEqual({ fill: 0, slideTo: CAPTURE_SHARES.preparing[1] });
  });

  it('counts clips on the rest, with the next clip sliding', () => {
    expect(captureStepView({ stage: 'starting', index: 0, total: 4 })).toEqual({ fill: 10, slideTo: 32 });
    expect(captureStepView({ stage: 'loading', index: 2, total: 4 })).toEqual({ fill: 54, slideTo: 76 });
    expect(captureStepView({ stage: 'capturing', index: 3, total: 4 })).toEqual({ fill: 76, slideTo: 98 });
    // No clip count: the whole clips' share slides.
    expect(captureStepView({ stage: 'starting', index: 0, total: 0 })).toEqual({ fill: 10, slideTo: 98 });
    expect(captureStepView({ stage: 'checking', index: 6, total: 12 })).toEqual({ fill: 99, slideTo: null });
  });

  it('never makes up a number for a report with no stage or count', () => {
    expect(captureStepView({ status: 'Starting' })).toEqual({ fill: 0, slideTo: null });
    expect(captureStepView({ stage: 'capturing', index: 9, total: 4 })).toEqual({ fill: 98, slideTo: 98 });
  });
});

describe('heldView', () => {
  it('never goes below what the bar already shows', () => {
    expect(heldView({ fill: 5, slideTo: 10 }, 7)).toEqual({ fill: 7, slideFrom: 7, slideWidth: 3 });
    expect(heldView({ fill: 5, slideTo: 6 }, 7)).toEqual({ fill: 7, slideFrom: null, slideWidth: 0 });
    expect(heldView({ fill: 50, slideTo: null }, 7)).toEqual({ fill: 50, slideFrom: null, slideWidth: 0 });
  });

  it('only moves forward across a whole batch of stages', () => {
    const reports = [
      { stage: 'preparing', index: 0, total: 0, measured: false },
      { stage: 'reading_again', index: 0, total: 1 },
      { stage: 'preparing', index: 0, total: 2, measured: false },
      { stage: 'preparing', index: 1.5, total: 2, measured: true },
      { stage: 'preparing', index: 2, total: 2, measured: true },
      { stage: 'starting', index: 0, total: 3 },
      { stage: 'loading', index: 0, total: 3 },
      { stage: 'capturing', index: 0, total: 3 },
      { stage: 'capturing', index: 1, total: 3 },
      { stage: 'loading', index: 2, total: 3 },
      { stage: 'capturing', index: 2, total: 3 },
      { stage: 'checking', index: 0, total: 3 },
      { stage: 'checking', index: 3, total: 3 },
    ];
    let shown = 0;
    for (const p of reports) {
      const next = heldView(captureStepView(p), shown).fill;
      expect(next).toBeGreaterThanOrEqual(shown);
      shown = next;
    }
    expect(shown).toBe(100);
  });
});

describe('the end of a batch', () => {
  it('says how long it took and how many clips landed', () => {
    expect(endLine({ status: 'Complete', clips_captured: 12, clips_total: 12 }, 372_000))
      .toBe('Done in 6 min 12 s: 12 clips captured');
    expect(endLine({ status: 'Complete', clips_captured: 10, clips_total: 12 }, 42_000))
      .toBe('Done in 42.0 s: 10 of 12 clips captured, 2 failed');
    expect(endLine({ status: 'Complete', clips_captured: 1, clips_total: 1 }, 42_000))
      .toBe('Done in 42.0 s: 1 clip captured');
    expect(endLine({ status: 'Complete' }, 4_200)).toBe('Done in 4.2 s');
    // Captured, but shorter than planned (#1401).
    expect(endLine({ status: 'Complete', clips_captured: 2, clips_total: 2, clips_short: 1 }, 42_000))
      .toBe('Done in 42.0 s: 2 clips captured, 1 shorter than planned');
  });

  // #1398's case S: the game recorded nothing, and the batch said
  // "Batch capture completed successfully!" (#1401).
  it('does not call a batch with a failed clip a success', () => {
    const t = completedToast({ status: 'Complete', clips_captured: 0, clips_total: 1 });
    expect(t.type).toBe('error');
    expect(t.text).toBe('Batch capture finished, but 1 of 1 clip failed: not marked Captured. See Last Batch and the activity log.');
    expect(t.text).not.toContain('successfully');
  });

  it('warns about a short clip and is a success only when every clip landed whole', () => {
    const short = completedToast({ status: 'Complete', clips_captured: 3, clips_total: 3, clips_short: 1 });
    expect(short).toEqual({ type: 'warning', text: 'Batch capture finished: 1 of 3 clips are shorter than planned. Check it before using it.' });
    expect(completedToast({ status: 'Complete', clips_captured: 3, clips_total: 3, clips_short: 0 }).type).toBe('success');
    // A batch that planned no takes has nothing to count.
    expect(completedToast({ status: 'Complete' }).type).toBe('success');
  });

  it('says a cancelled or failed batch as today', () => {
    expect(endLine({ status: 'Cancelled', cancelled: true, clips_captured: 2, clips_total: 5 }, 1000)).toBe('Cancelled');
    expect(endLine({ error: true, status: 'Failed to launch HLAE: x' }, 1000)).toBe('Error: Failed to launch HLAE: x');
    expect(endKind({ error: true })).toBe('error');
    expect(endKind({ status: 'Cancelled', cancelled: true })).toBe('cancelled');
    expect(endKind({ status: 'Complete' })).toBe('completed');
  });

  // #1888: a cancel before the game started ends on its step's line, and is
  // still a cancel, not "completed successfully" or an error.
  it('reads every early cancel as a cancel and keeps its step line', () => {
    for (const status of [
      'Capture cancelled before the game started. Nothing was captured.',
      'Capture cancelled while making a trimmed copy. Nothing was captured.',
    ]) {
      const p = { running: false, cancelled: true, status };
      expect(endKind(p)).toBe('cancelled');
      expect(endLine(p, 1000)).toBe(status);
      expect(stopToast(endKind(p), p)).toEqual({ text: 'Batch capture cancelled.', type: 'info' });
    }
  });

  // #1685: Render While Capturing ending the batch is not a Cancel.
  it('tells a stop for room from the player cancelling', () => {
    const room = { status: 'Stopped for room', stopped_for: 'room', stopped_clip: 13, stopped_why: 'clip 13 needs 1.0 GB more on G:' };
    expect(endKind(room)).toBe('room_stop');
    expect(endLine(room, 1000)).not.toBe('Cancelled');
    const toast = stopToast('room_stop', room);
    expect(toast.type).toBe('warning');
    expect(toast.text).toContain('before clip 13');
    expect(toast.text).not.toMatch(/cancel/i);
    // It raises a Windows notification too; a Cancel (below) has no title for one (#1704).
    expect(toast.notifyTitle).toBe('Captures stopped early');
    expect(stopToast('cancelled', { status: 'Cancelled', cancelled: true })).toEqual({ text: 'Batch capture cancelled.', type: 'info' });
  });

  // #2014: a stop for an unplugged capture drive says the drive, never room.
  it('tells a stop for a gone capture drive from a stop for room', () => {
    const gone = { status: 'Stopped: capture drive unplugged', stopped_for: 'drive_gone', stopped_clip: 4, stopped_why: "clip 4's capture drive G: has not been readable for a minute (unplugged?)" };
    expect(endKind(gone)).toBe('drive_stop');
    expect(endLine(gone, 1000)).toBe('Stopped: capture drive unplugged');
    const toast = stopToast('drive_stop', gone);
    expect(toast.type).toBe('warning');
    // The clip and its drive come first, and it raises a Windows notification
    // too, as a stop for room does (#1704): the player is mostly away.
    expect(toast.text).toBe("Clip 4's capture drive G: has not been readable for a minute (unplugged?). The batch stopped before clip 4. The clips recorded so far are kept.");
    expect(toast.notifyTitle).toBe('Captures stopped early');
    expect(toast.text).not.toMatch(/room/i);
  });

  it("words a gone drive's stop in the end log and Last Batch, never as room", () => {
    expect(STRINGS.CAPTURE_PROGRESS.endLog('drive_stop', '2 min', 1, 2))
      .toBe('[capture] stopped because a capture drive was unplugged after 2 min: 1 of 2 clips captured');
    expect(STRINGS.CAPTURE_PROGRESS.endLog('room_stop', '2 min', 1, 2))
      .toBe('[capture] stopped for lack of room after 2 min: 1 of 2 clips captured');
    expect(STRINGS.BATCH_RESULTS.outcome('drive_stop', '')).toBe("Stopped: the next clip's capture drive was unplugged.");
    expect(STRINGS.BATCH_RESULTS.notReachedBy('drive_gone')).toBe('Not reached: the batch stopped first because its capture drive was unplugged');
    expect(STRINGS.BATCH_RESULTS.cutShortBy('drive_gone')).not.toMatch(/room/);
  });

  it('says a stop after a clip as the user\'s own, not as a cancel or a fault', () => {
    const p = { running: false, status: 'Stopped after a clip', stopped_for: 'after_clip', clips_captured: 3, clips_total: 9 };
    expect(endKind(p)).toBe('clip_stop');
    expect(endLine(p, 1000)).toBe('Stopped after a clip');
    const toast = stopToast('clip_stop', p);
    expect(toast.type).toBe('info');
    expect(toast.text).toContain('as you asked');
    expect(toast.notifyTitle).toBe(undefined);
  });

  // Windows cuts a closed notification after a few words (#1704).
  it('starts a room stop with the clip and what it is short', () => {
    const text = (stopped_why) => stopToast('room_stop', { stopped_clip: 13, stopped_why }).text;
    const rest = '. The batch stopped before clip 13. The clips recorded so far are kept.';
    expect(text('clip 13 needs 1.0 GB more on G:')).toBe(`Clip 13 needs 1.0 GB more on G:${rest}`);
    // A reason that ends its own sentence gets no second full stop.
    expect(text('clip 13 needs 1.0 GB more on G:, or add a folder.')).toBe(`Clip 13 needs 1.0 GB more on G:, or add a folder${rest}`);
  });
});

describe('createCaptureProgress', () => {
  it('runs a clock on the line, logs the start and the end, and ends on Done in', () => {
    vi.useFakeTimers();
    let t = 1_000;
    const statusEl = { textContent: '', title: '' };
    const log = vi.fn();
    const progress = createCaptureProgress({ statusEl, container: null, now: () => t, log });

    progress.update({ running: true, stage: 'capturing', index: 0, total: 2, status: 'Capturing clip 1 of 2 (anzio.dem)' });
    expect(progress.isRunning()).toBe(true);
    expect(log).toHaveBeenCalledWith('[capture] started');
    expect(statusEl.textContent).toBe('Capturing clip 1 of 2 (anzio.dem) · 0:00');

    t = 66_000;
    vi.advanceTimersByTime(1000);
    expect(statusEl.textContent).toBe('Capturing clip 1 of 2 (anzio.dem) · 1:05');

    // A clip boundary's estimate counts down on the line.
    progress.update({ running: true, stage: 'capturing', index: 1, total: 2, status: 'Capturing clip 2 of 2 (anzio.dem)', seconds_left: 240 });
    expect(statusEl.textContent).toBe('Capturing clip 2 of 2 (anzio.dem) · about 4 min left · 1:05');

    // The check of the takes has no time left.
    progress.update({ running: true, stage: 'checking', index: 0, total: 2, status: 'Checking the takes: 0 of 2' });
    expect(statusEl.textContent).toBe('Checking the takes: 0 of 2 · 1:05');

    t = 373_000;
    progress.end({ running: false, status: 'Complete', clips_captured: 2, clips_total: 2 });
    expect(progress.isRunning()).toBe(false);
    expect(statusEl.textContent).toBe('Done in 6 min 12 s: 2 clips captured');
    expect(log).toHaveBeenLastCalledWith('[capture] completed after 6 min 12 s: 2 of 2 clips captured');

    // The log line carries the footer's failed and short counts (#1401).
    const log2 = vi.fn();
    const p2 = createCaptureProgress({ statusEl, container: null, now: () => t, log: log2 });
    p2.update({ running: true, stage: 'capturing', index: 0, total: 3 });
    p2.end({ running: false, status: 'Complete', clips_captured: 2, clips_total: 3, clips_short: 1 });
    expect(log2).toHaveBeenLastCalledWith('[capture] completed after 0.0 s: 2 of 3 clips captured, 1 failed, 1 shorter than planned');
  });

  it('logs and says a stop for room as that, not as a cancel (#1685)', () => {
    const statusEl = { textContent: '', title: '' };
    const log = vi.fn();
    const progress = createCaptureProgress({ statusEl, container: null, now: () => 0, log });
    progress.update({ running: true, stage: 'capturing', index: 0, total: 31 });
    progress.end({ running: false, status: 'Stopped for room', stopped_for: 'room', stopped_clip: 13, clips_captured: 12, clips_total: 31 });
    expect(log).toHaveBeenLastCalledWith('[capture] stopped for lack of room after 0.0 s: 12 of 31 clips captured');
    expect(statusEl.textContent).toBe('Stopped: no room');
  });

  it('keeps the hold line on through the clock and later reports', () => {
    vi.useFakeTimers();
    let t = 1_000;
    const statusEl = { textContent: '', title: '' };
    const progress = createCaptureProgress({ statusEl, container: null, now: () => t });

    progress.update({ running: true, stage: 'capturing', index: 1, total: 4, status: 'Capturing clip 2 of 4 (anzio.dem)' });
    progress.setRoom({ text: 'Will wait after this clip', replaces: false });
    expect(statusEl.textContent).toBe('Capturing clip 2 of 4 (anzio.dem) · Will wait after this clip · 0:00');

    // Held: nothing records, so the hold's line is the whole line, through
    // the clock's redraw and the next clip report alike.
    progress.setRoom({ text: 'Waiting for renders to free 6 GB for the next clip', replaces: true });
    t = 11_000;
    vi.advanceTimersByTime(1000);
    expect(statusEl.textContent).toBe('Waiting for renders to free 6 GB for the next clip · 0:10');
    progress.update({ running: true, stage: 'capturing', index: 2, total: 4, status: 'Capturing clip 3 of 4 (anzio.dem)' });
    expect(statusEl.textContent).toBe('Waiting for renders to free 6 GB for the next clip · 0:10');

    progress.setRoom(null);
    expect(statusEl.textContent).toBe('Capturing clip 3 of 4 (anzio.dem) · 0:10');
    progress.end({ running: false, status: 'Complete', clips_captured: 4, clips_total: 4 });
  });

  it('logs nothing for a batch refused before it ran', () => {
    const statusEl = { textContent: '', title: '' };
    const log = vi.fn();
    const progress = createCaptureProgress({ statusEl, container: null, log });
    progress.end({ running: false, error: true, status: 'No highlights in the batch' });
    expect(log).not.toHaveBeenCalled();
    expect(statusEl.textContent).toBe('Error: No highlights in the batch');
  });
});
