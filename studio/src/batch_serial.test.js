import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { batchSerial, bumpBatchSerial } from './batch_serial.js';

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
