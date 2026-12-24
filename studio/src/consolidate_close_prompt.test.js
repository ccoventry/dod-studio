import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: () => {} }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: async () => true, dismissThemedConfirm: () => {} }));

const { confirmCloseDuringConsolidate } = await import('./consolidate_close_prompt.js');

const moves = (kind, stopMoving = vi.fn(async () => {})) => ({ moveKind: () => kind, stopMoving });

describe('closing Studio while demos move (#872)', () => {
  it('asks nothing when none do', async () => {
    const confirm = vi.fn();
    expect(await confirmCloseDuringConsolidate(moves(null), { confirm })).toBe(true);
    expect(await confirmCloseDuringConsolidate(undefined, { confirm })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('stops the move and waits for it before closing', async () => {
    let end;
    const demoMoves = moves('run', vi.fn(() => new Promise((resolve) => { end = resolve; })));
    const confirm = vi.fn((_message, { hideConfirm } = {}) => (hideConfirm ? new Promise(() => {}) : Promise.resolve(true)));
    let closed = false;
    const closing = confirmCloseDuringConsolidate(demoMoves, { confirm, wait: () => new Promise(() => {}), log: () => {} })
      .then((ok) => { closed = ok; });
    await vi.waitFor(() => expect(demoMoves.stopMoving).toHaveBeenCalled());
    expect(closed).toBe(false);
    end();
    await closing;
    expect(closed).toBe(true);
  });

  it('keeps Studio open and the demos moving on Keep Studio open', async () => {
    const demoMoves = moves('undo');
    const confirm = vi.fn(async () => false);
    expect(await confirmCloseDuringConsolidate(demoMoves, { confirm, log: () => {} })).toBe(false);
    expect(demoMoves.stopMoving).not.toHaveBeenCalled();
    expect(confirm.mock.calls[0][0]).toContain('put back');
  });
});
