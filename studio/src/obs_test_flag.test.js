import { describe, it, expect, afterEach } from 'vitest';
import { setObsTestBatch, setTestCaptureBatch, isTestBatch } from './obs_test_flag.js';

describe('test batch flag', () => {
  afterEach(() => { setObsTestBatch(false); setTestCaptureBatch(false); });

  it('is set by an OBS capture test or a Test Capture, and each clears only its own', () => {
    expect(isTestBatch()).toBe(false);
    setObsTestBatch(true);
    expect(isTestBatch()).toBe(true);
    setTestCaptureBatch(true);
    setObsTestBatch(false);
    expect(isTestBatch()).toBe(true);
    setTestCaptureBatch(false);
    expect(isTestBatch()).toBe(false);
  });
});
