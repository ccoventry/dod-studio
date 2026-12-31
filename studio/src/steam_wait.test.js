import { describe, it, expect } from 'vitest';
import { waitForSteam } from './steam_wait.js';

const noSleep = () => Promise.resolve();

describe('waitForSteam', () => {
  it('resolves ready as soon as Steam is signed in', async () => {
    const states = ['signed_out', 'signed_out', 'ready'];
    let calls = 0;
    const result = await waitForSteam(async () => states[calls++], { timeoutMs: 10000, sleep: noSleep });
    expect(result).toBe('ready');
    expect(calls).toBe(3);
  });

  it('gives up after the timeout', async () => {
    let calls = 0;
    const result = await waitForSteam(async () => { calls += 1; return 'signed_out'; }, { timeoutMs: 5000, pollMs: 1000, sleep: noSleep });
    expect(result).toBe('timeout');
    expect(calls).toBe(5);
  });

  it('stops when cancelled, without asking again', async () => {
    let calls = 0;
    let cancelled = false;
    const result = await waitForSteam(
      async () => { calls += 1; cancelled = true; return 'not_running'; },
      { timeoutMs: 10000, sleep: noSleep, isCancelled: () => cancelled }
    );
    expect(result).toBe('cancelled');
    expect(calls).toBe(1);
  });

  /** Runs the wait over `states`, one a second; the last one goes on for good. */
  async function waitOver(states, options = {}) {
    let calls = 0;
    const result = await waitForSteam(
      async () => states[Math.min(calls++, states.length - 1)],
      { timeoutMs: 120000, sleep: noSleep, ...options }
    );
    return { result, seconds: calls };
  }

  it('ends 10 seconds after a Steam that showed up is closed', async () => {
    const states = ['not_running', 'not_running', 'signed_out', 'signed_out', 'not_running'];
    expect(await waitOver(states)).toEqual({ result: 'closed', seconds: 14 });
  });

  it('ends for a Steam that was at its sign-in window as the wait began', async () => {
    expect(await waitOver(['not_running'], { running: true })).toEqual({ result: 'closed', seconds: 10 });
  });

  it('gives a Steam that was only just started the whole time to show up', async () => {
    expect(await waitOver(['not_running'])).toEqual({ result: 'timeout', seconds: 120 });
    const slow = [...Array(60).fill('not_running'), 'signed_out', 'ready'];
    expect(await waitOver(slow)).toEqual({ result: 'ready', seconds: 62 });
  });

  it('carries on when Steam restarts itself, however often', async () => {
    const gone = Array(9).fill('not_running');
    const states = ['signed_out', ...gone, 'signed_out', ...gone, 'signed_out', 'ready'];
    expect(await waitOver(states)).toEqual({ result: 'ready', seconds: 22 });
  });
});
