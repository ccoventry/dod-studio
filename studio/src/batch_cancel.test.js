import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SILENT_MS, createBatchCancel } from './batch_cancel.js';

describe('a batch Cancel Batch was pressed on', () => {
  let onSilent;
  let cancel;
  beforeEach(() => {
    vi.useFakeTimers();
    onSilent = vi.fn();
    cancel = createBatchCancel({ onSilent });
  });
  afterEach(() => vi.useRealTimers());

  it('is cancelled until it has ended', () => {
    expect(cancel.isAsked()).toBe(false);
    cancel.ask();
    expect(cancel.isAsked()).toBe(true);
    cancel.over();
    expect(cancel.isAsked()).toBe(false);
    vi.advanceTimersByTime(2 * SILENT_MS);
    expect(onSilent).not.toHaveBeenCalled();
  });

  it('is waited for as long as it reports, and let go once it is silent', () => {
    cancel.ask();
    for (let i = 0; i < 5; i += 1) {
      vi.advanceTimersByTime(SILENT_MS - 1);
      cancel.heard();
    }
    expect(cancel.isAsked()).toBe(true);
    vi.advanceTimersByTime(SILENT_MS);
    expect(cancel.isAsked()).toBe(false);
    expect(onSilent).toHaveBeenCalledTimes(1);
  });

  it('is not started by the reports of a batch nobody cancelled', () => {
    cancel.heard();
    vi.advanceTimersByTime(2 * SILENT_MS);
    expect(cancel.isAsked()).toBe(false);
    expect(onSilent).not.toHaveBeenCalled();
  });
});
