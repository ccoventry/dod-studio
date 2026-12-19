import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', async (importOriginal) => ({ ...(await importOriginal()), logFrontendEvent: vi.fn() }));

const { JOB, jobOutcome } = await import('./queue_multimap.js');

describe('how a split or repair handler ended', () => {
  it('is done when it answers true or nothing', () => {
    expect([jobOutcome(true), jobOutcome(undefined)]).toEqual([JOB.DONE, JOB.DONE]);
  });

  it('is failed when it answers false', () => {
    expect(jobOutcome(false)).toBe(JOB.FAILED);
  });

  it('is cancelled when it answers cancelled', () => {
    expect(jobOutcome('cancelled')).toBe(JOB.CANCELLED);
  });
});
