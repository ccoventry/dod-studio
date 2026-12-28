import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

let send = null;
const unlisten = vi.fn();
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { listen } = await import('@tauri-apps/api/event');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

const step = (extra = {}) => ({
  job: 'review', status: 'Checking a.dem (40%)', done: false, percent: 9.5, demo: 12, demos: 124, ...extra,
});

describe('copyProgressUpdate', () => {
  let copyProgressUpdate;
  beforeEach(async () => { ({ copyProgressUpdate } = await import('./copy_progress.js')); });

  it("says which of a review's demos a step is on, and how far the review is", () => {
    expect(copyProgressUpdate(step(), 'review')).toEqual({
      view: { text: 'Demo 12 of 124: Checking a.dem (40%)', pct: 9.5, indeterminate: false },
    });
  });

  it("doesn't number the only demo", () => {
    const only = step({ job: 'preview', demo: 1, demos: 1, percent: 40 });
    expect(copyProgressUpdate(only, 'preview').view.text).toBe('Checking a.dem (40%)');
  });

  it('never moves the bar back', () => {
    expect(copyProgressUpdate(step({ percent: 50 }), 'review', 80).view.pct).toBe(80);
    expect(copyProgressUpdate(step({ percent: 90 }), 'review', 80).view.pct).toBe(90);
  });

  it('slides the bar for a step that cannot be measured', () => {
    const waiting = { job: 'review', status: 'Starting the game…', done: false, percent: null, demo: null, demos: null };
    expect(copyProgressUpdate(waiting, 'review', 80)).toEqual({
      view: { text: 'Starting the game…', pct: 80, indeterminate: true },
    });
  });

  it("leaves the other job's events alone", () => {
    expect(copyProgressUpdate(step(), 'preview')).toBeNull();
  });

  it('toasts the last line, once the preview plays the copy', () => {
    expect(copyProgressUpdate({ job: 'preview', status: 'plays a trimmed copy', done: true }, 'preview'))
      .toEqual({ toast: 'plays a trimmed copy' });
  });

  it('ignores an event with no status', () => {
    expect(copyProgressUpdate(null, 'review')).toBeNull();
    expect(copyProgressUpdate({ job: 'review', done: true }, 'review')).toBeNull();
    expect(copyProgressUpdate({ job: 'review', status: '' }, 'review')).toBeNull();
  });
});

// A page with both lines: each selector is an element with what the line uses.
function fakePage() {
  const els = {};
  const el = (sel) => {
    els[sel] ??= {
      textContent: '', hidden: true, style: {},
      classList: { toggle: () => {}, remove: () => {} },
      querySelector: () => ({ style: {} }),
    };
    return els[sel];
  };
  el('#scan-status').textContent = 'Found 124 demos';
  return { querySelector: el };
}

describe('the status lines (#1962)', () => {
  let page;
  let mod;
  let queue;
  const line = () => page.querySelector('#scan-status').textContent;

  beforeEach(async () => {
    vi.resetModules();
    vi.useFakeTimers();
    page = fakePage();
    vi.stubGlobal('document', page);
    unlisten.mockClear();
    listen.mockReset();
    listen.mockImplementation(async (_name, handler) => {
      send = (payload) => handler({ payload });
      return unlisten;
    });
    showToast.mockClear();
    mod = await import('./copy_progress.js');
    queue = (await import('./queue_progress.js')).queueProgress();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("a review's steps go on the queue's line, which says what it did before once it ends", async () => {
    const stop = await mod.watchReviewCopies();
    expect(line()).toContain(STRINGS.REVIEW.CHECKING_DEMOS);
    send(step());
    expect(line()).toContain('Demo 12 of 124: Checking a.dem (40%)');
    expect(page.querySelector('#scan-progress').hidden).toBe(false);
    stop();
    expect(line()).toBe('Found 124 demos');
    expect(page.querySelector('#scan-progress').hidden).toBe(true);
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it('a scan that was running gets the line back, where it got to', async () => {
    const scan = queue.begin({ text: 'Scanning 1 of 9' });
    const stop = await mod.watchReviewCopies();
    send(step());
    queue.show(scan, { text: 'Scanning 5 of 9' });
    expect(line()).toContain('Demo 12 of 124');
    stop();
    expect(line()).toContain('Scanning 5 of 9');
    queue.end(scan, 'Scan done');
    expect(line()).toBe('Scan done');
  });

  it("a scan started meanwhile keeps the line, and its result stays when the review ends", async () => {
    const stop = await mod.watchReviewCopies();
    const scan = queue.begin({ text: 'Scanning 1 of 9' });
    send(step());
    expect(line()).toContain('Scanning 1 of 9');
    stop();
    expect(line()).toContain('Scanning 1 of 9');
    queue.end(scan, 'Scan done');
    expect(line()).toBe('Scan done');
  });

  it("a preview's line shows only while it works, and leaves the queue's alone", async () => {
    const row = page.querySelector('#preview-progress');
    const starting = [];
    const stop = await mod.watchPreviewCopies(() => starting.push(mod.previewIsStarting()));
    expect(row.hidden).toBe(false);
    send(step({ job: 'preview', demo: 1, demos: 1 }));
    expect(page.querySelector('#preview-progress-text').textContent).toContain('Checking a.dem (40%)');
    expect(line()).toBe('Found 124 demos');
    stop();
    expect(row.hidden).toBe(true);
    expect(starting).toEqual([true, false]);
  });

  it('without the event, the job still runs and the line still goes back', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    listen.mockRejectedValueOnce(new Error('no events'));
    const stop = await mod.watchReviewCopies();
    stop();
    expect(line()).toBe('Found 124 demos');
    error.mockRestore();
  });
});

describe('toastPreviewCopies', () => {
  beforeEach(() => showToast.mockClear());

  it('toasts each line a started preview returned', async () => {
    const { toastPreviewCopies } = await import('./copy_progress.js');
    toastPreviewCopies(['Plays a trimmed copy', 'Plays a converted copy']);
    expect(showToast.mock.calls).toEqual([
      ['Plays a trimmed copy', 'info', 8000],
      ['Plays a converted copy', 'info', 8000],
    ]);
  });

  it('toasts nothing when a preview plays no copy', async () => {
    const { toastPreviewCopies } = await import('./copy_progress.js');
    toastPreviewCopies(null);
    toastPreviewCopies([]);
    expect(showToast).not.toHaveBeenCalled();
  });
});
