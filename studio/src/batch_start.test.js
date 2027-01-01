import { describe, it, expect, vi } from 'vitest';
import { onBatchStart } from './batch_start.js';

function rig() {
  const handlers = {};
  const listen = vi.fn((name, fn) => {
    handlers[name] = fn;
    return Promise.resolve(() => {});
  });
  const status = (running) => handlers.capture_status({ payload: { running } });
  return { listen, status };
}

describe("a batch's start, for the lines that clear at the next one (#2388)", () => {
  it('calls onStart once per start, not on a repeated running status', () => {
    const { listen, status } = rig();
    const onStart = vi.fn();
    onBatchStart(listen, onStart);
    expect(listen).toHaveBeenCalledWith('capture_status', expect.any(Function));
    status(true);
    status(true);
    expect(onStart).toHaveBeenCalledTimes(1);
    status(false);
    status(true);
    expect(onStart).toHaveBeenCalledTimes(2);
  });

  it('does not call onStart when no batch runs', () => {
    const { listen, status } = rig();
    const onStart = vi.fn();
    onBatchStart(listen, onStart);
    status(false);
    expect(onStart).not.toHaveBeenCalled();
  });

  it('calls onIdle on every status that says no batch runs', () => {
    const { listen, status } = rig();
    const onIdle = vi.fn();
    onBatchStart(listen, () => {}, onIdle);
    status(false);
    status(true);
    expect(onIdle).toHaveBeenCalledTimes(1);
    status(false);
    expect(onIdle).toHaveBeenCalledTimes(2);
  });

  it("returns listen's promise, for the caller's own catch", async () => {
    const failed = new Error('no listener');
    const listen = vi.fn(() => Promise.reject(failed));
    await expect(onBatchStart(listen, () => {})).rejects.toBe(failed);
  });
});
