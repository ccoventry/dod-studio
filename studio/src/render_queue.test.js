import { describe, it, expect, vi } from 'vitest';
vi.mock('./ipc_bridge.js', () => ({ queueRenderBatch: vi.fn(), startQueuedRender: vi.fn() }));
import { handOver, isRenderInHand, isRenderStarting, keepInHand, queueWhenFree, scanBusy, startRenders, watchRenderStarts } from './render_queue.js';

const BUSY = 'A scan for takes is already running — wait for it to finish.';

describe('queueing takes to render', () => {
  it('tells a scan that holds the queue from any other refusal', () => {
    expect(scanBusy(BUSY)).toBe(true);
    expect(scanBusy('disk full')).toBe(false);
  });

  it('a scan that is running is waited for', async () => {
    let busy = 2;
    const queue = vi.fn(async () => { if (busy-- > 0) throw new Error(BUSY); return { total: 1 }; });
    const wait = vi.fn(async () => {});
    expect(await queueWhenFree({ a: 1 }, { queue, wait })).toEqual({ total: 1 });
    expect(queue).toHaveBeenCalledTimes(3);
    expect(wait).toHaveBeenCalledWith(500);
  });

  it('gives up on one that goes on, and at once on any other refusal', async () => {
    const wait = vi.fn(async () => {});
    const forever = vi.fn(async () => { throw new Error(BUSY); });
    await expect(queueWhenFree({}, { queue: forever, wait, retries: 3 })).rejects.toThrow('already running');
    expect(forever).toHaveBeenCalledTimes(4);
    const full = vi.fn(async () => { throw new Error('disk full'); });
    await expect(queueWhenFree({}, { queue: full, wait })).rejects.toThrow('disk full');
    expect(full).toHaveBeenCalledTimes(1);
  });
});

describe('a Start on its way', () => {
  it('is known until it answers, also with a refusal', async () => {
    let answer;
    const heard = vi.fn();
    const stop = watchRenderStarts(heard);
    const start = vi.fn(() => new Promise((done) => { answer = done; }));
    const done = startRenders({ handoff: true }, start);
    expect(start).toHaveBeenCalledWith({ handoff: true });
    expect(isRenderStarting()).toBe(true);
    answer();
    await done;
    expect(isRenderStarting()).toBe(false);
    expect(heard).toHaveBeenCalledTimes(2);
    stop();
    await expect(startRenders({}, async () => { throw new Error('no'); })).rejects.toThrow('no');
    expect(isRenderStarting()).toBe(false);
    expect(heard).toHaveBeenCalledTimes(2);
  });

  it('takes are in hand from before the Start until it answered', async () => {
    const heard = vi.fn(() => isRenderInHand());
    const stop = watchRenderStarts(heard);
    let go;
    const work = keepInHand(async () => {
      await new Promise((done) => { go = done; });
      await startRenders({}, async () => { throw new Error('no'); });
    });
    expect(isRenderInHand()).toBe(true);
    expect(isRenderStarting()).toBe(false);
    go();
    await expect(work).rejects.toThrow('no');
    expect(isRenderInHand()).toBe(false);
    expect(heard.mock.results.at(-1).value).toBe(false);
    stop();
  });

  it('a hand-over names the counts of the queue it follows', async () => {
    const start = vi.fn(async () => {});
    await handOver({ total: 1, clears: 1, batches_ended: 2, cancels: 3 }, start);
    expect(start).toHaveBeenCalledWith({ handoff: true, clearsSeen: 1, endsSeen: 2, cancelsSeen: 3 });
  });
});
