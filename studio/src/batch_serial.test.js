import { describe, it, expect, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  batchSerial, bumpBatchSerial, batchStopped, batchChecked, whenBatchSettled,
} from './batch_serial.js';

describe('the running batch serial (#1835)', () => {
  it('changes with every new batch and stays put in between', () => {
    const first = batchSerial();
    expect(batchSerial()).toBe(first);
    bumpBatchSerial();
    const second = batchSerial();
    expect(second).not.toBe(first);
    bumpBatchSerial();
    expect(batchSerial()).not.toBe(second);
  });

  // capture_pane.js needs the whole app to load, so its one call is read from
  // the source: the first running report of any batch, a test clip included,
  // bumps the serial before the test-batch check.
  it('capture_pane bumps it for every batch, test batches included', () => {
    const source = readFileSync(new URL('./capture_pane.js', import.meta.url), 'utf8');
    expect(source).toMatch(/!capturingInFlight && !captureProgress\.isRunning\(\)\) \{ bumpBatchSerial\(\); if \(!testBatch\) batchStarted\(\); \}/);
  });
});

/** Whether `whenBatchSettled(id, ms)` has resolved after `ms` of fake time. */
async function settledWithin(id, ms) {
  let done = false;
  whenBatchSettled(id, 60000).then(() => { done = true; });
  await vi.advanceTimersByTimeAsync(ms);
  return done;
}

describe('a batch settles once its take check has marked its clips (#1981 review)', () => {
  it('waits for the take check that follows the end, and no longer', async () => {
    vi.useFakeTimers();
    try {
      bumpBatchSerial();
      const id = batchSerial();
      batchStopped(true);
      expect(await settledWithin(id, 1000)).toBe(false);
      batchChecked();
      expect(await settledWithin(id, 200)).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it('settles at its end when no take check follows', async () => {
    vi.useFakeTimers();
    try {
      bumpBatchSerial();
      const id = batchSerial();
      expect(await settledWithin(id, 500)).toBe(false);
      batchStopped(false);
      expect(await settledWithin(id, 200)).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it('an earlier batch settling does not settle a later one', async () => {
    vi.useFakeTimers();
    try {
      bumpBatchSerial();
      batchStopped(false);
      bumpBatchSerial();
      expect(await settledWithin(batchSerial(), 500)).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it('gives up after its time', async () => {
    vi.useFakeTimers();
    try {
      bumpBatchSerial();
      let done = false;
      whenBatchSettled(batchSerial(), 1000).then(() => { done = true; });
      await vi.advanceTimersByTimeAsync(900);
      expect(done).toBe(false);
      await vi.advanceTimersByTimeAsync(300);
      expect(done).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  // capture_pane.js needs the whole app to load, so its calls are read from
  // the source: the end reports whether a take check follows, and the take
  // check reports before its early return for a batch with no clips.
  it('capture_pane reports each batch end and its take check', () => {
    const source = readFileSync(new URL('./capture_pane.js', import.meta.url), 'utf8');
    expect(source).toMatch(/capturingInFlight = false;\n\s*\/\/[^\n]*\n\s*batchStopped\(!testBatch && payload\.no_take_check !== true\);/);
    expect(source).toMatch(/batchChecked\(\);\n\s*if \(total === 0\) return;/);
  });
});
