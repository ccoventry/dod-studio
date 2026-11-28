import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: () => {} }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: async () => true }));
vi.mock('./p47_convert_pane.js', () => ({ p47RunKind: () => null, stopP47Run: async () => {} }));

const { confirmCloseDuringP47 } = await import('./p47_close_prompt.js');

describe('confirmCloseDuringP47', () => {
  it('lets the window close at once when nothing runs', async () => {
    const confirm = vi.fn();
    expect(await confirmCloseDuringP47({ runKind: () => null, confirm, log: () => {} })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });
  it('stops a running convert after its demo before closing', async () => {
    const order = [];
    const stop = vi.fn(async () => { order.push('stopped'); });
    const ok = await confirmCloseDuringP47({
      runKind: () => 'convert', stop, confirm: async () => { order.push('asked'); return true; }, log: () => {},
    });
    expect(ok).toBe(true);
    expect(order).toEqual(['asked', 'stopped']);
  });
  it('keeps Studio open, and the run going, on Keep open', async () => {
    const stop = vi.fn();
    const ok = await confirmCloseDuringP47({ runKind: () => 'undo', stop, confirm: async () => false, log: () => {} });
    expect(ok).toBe(false);
    expect(stop).not.toHaveBeenCalled();
  });
});
