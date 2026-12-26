import { describe, it, expect, vi } from 'vitest';

// The command runs off the window's thread (#873), so ipc_bridge sends the
// lines one at a time to keep them in order.
const sent = [];
const answers = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd, { message }) => {
    sent.push(message);
    return new Promise((resolve, reject) => answers.push({ resolve, reject }));
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('@tauri-apps/api/app', () => ({ getVersion: vi.fn(async () => '0.0.0') }));
vi.mock('@tauri-apps/plugin-opener', () => ({ revealItemInDir: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { logFrontendEvent, drainFrontendLog } = await import('./ipc_bridge.js');
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
// Answers every line an earlier test left waiting, so the queue starts empty.
async function emptyQueue() {
  answers.forEach((answer) => answer.resolve());
  await settle();
  sent.length = 0;
  answers.length = 0;
}

describe('logFrontendEvent', () => {
  it('sends the next line only once the last one is written, and a failure stops nothing', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    logFrontendEvent('one');
    logFrontendEvent('two');
    logFrontendEvent('three');
    await settle();
    expect(sent).toEqual(['one']);
    answers[0].reject(new Error('disk'));
    await settle();
    expect(sent).toEqual(['one', 'two']);
    answers[1].resolve();
    await settle();
    expect(sent).toEqual(['one', 'two', 'three']);
    expect(error).toHaveBeenCalledTimes(1);
    error.mockRestore();
  });

  it('drainFrontendLog waits for the lines queued before it, so the close keeps its last lines (#2012)', async () => {
    await emptyQueue();
    logFrontendEvent('held-back toast');
    logFrontendEvent('closed without saving');
    let drained = false;
    const drain = drainFrontendLog().then(() => { drained = true; });
    await settle();
    answers[0].resolve();
    await settle();
    expect(drained).toBe(false);
    answers[1].resolve();
    await drain;
    expect(sent).toEqual(['held-back toast', 'closed without saving']);
  });

  it('drainFrontendLog gives up after its cap when a line never gets its answer (#2012)', async () => {
    await emptyQueue();
    vi.useFakeTimers();
    logFrontendEvent('stuck');
    let drained = false;
    const drain = drainFrontendLog(1000).then(() => { drained = true; });
    await vi.advanceTimersByTimeAsync(999);
    expect(drained).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    await drain;
    expect(drained).toBe(true);
    answers[0].resolve();
    vi.useRealTimers();
  });
});
