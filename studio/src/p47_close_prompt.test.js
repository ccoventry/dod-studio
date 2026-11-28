import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: () => {} }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: async () => true, dismissThemedConfirm: () => {} }));
vi.mock('./p47_convert_pane.js', () => ({ p47RunKind: () => null, stopP47Run: async () => {} }));

const { confirmCloseDuringP47 } = await import('./p47_close_prompt.js');
const { STRINGS } = await import('./strings.js');

/** A wait that never ends on its own: the test ends it. */
const manualWait = () => {
  let fire;
  const wait = vi.fn(() => new Promise((resolve) => { fire = resolve; }));
  return { wait, fire: () => fire() };
};

describe('confirmCloseDuringP47', () => {
  it('lets the window close at once when nothing runs', async () => {
    const confirm = vi.fn();
    expect(await confirmCloseDuringP47({ runKind: () => null, confirm, log: () => {} })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('says it is stopping, waits for the run to end, then closes', async () => {
    const order = [];
    const stop = vi.fn(async () => { order.push('stopped'); });
    const messages = [];
    const confirm = vi.fn((message) => {
      messages.push(message);
      order.push('dialog');
      // The question says yes; the stopping line waits to be dismissed.
      return messages.length === 1 ? Promise.resolve(true) : new Promise(() => {});
    });
    const dismiss = vi.fn();
    const { wait } = manualWait();
    const ok = await confirmCloseDuringP47({ runKind: () => 'convert', stop, confirm, dismiss, wait, log: () => {} });
    expect(ok).toBe(true);
    expect(messages[1]).toBe(STRINGS.P47.STOPPING_MESSAGE);
    expect(order).toEqual(['dialog', 'stopped', 'dialog']);
    // The stopping line closed itself once the run ended.
    expect(dismiss).toHaveBeenCalled();
  });

  it('offers Close anyway when the run takes too long to stop', async () => {
    const stop = vi.fn(() => new Promise(() => {})); // never ends
    const labels = [];
    const confirm = vi.fn((_message, { confirmLabel } = {}) => {
      labels.push(confirmLabel);
      if (confirmLabel === STRINGS.P47.CLOSE_ANYWAY_BUTTON || confirmLabel === STRINGS.P47.CLOSE_BUTTON) {
        return Promise.resolve(true);
      }
      return new Promise(() => {}); // the stopping line: no answer
    });
    const { wait, fire } = manualWait();
    const closing = confirmCloseDuringP47({ runKind: () => 'undo', stop, confirm, dismiss: () => {}, wait, log: () => {} });
    await vi.waitFor(() => expect(wait).toHaveBeenCalled());
    expect(labels).not.toContain(STRINGS.P47.CLOSE_ANYWAY_BUTTON);
    fire();
    expect(await closing).toBe(true);
    expect(labels).toContain(STRINGS.P47.CLOSE_ANYWAY_BUTTON);
  });

  it('keeps Studio open, and the run going, on Keep open', async () => {
    const stop = vi.fn();
    const ok = await confirmCloseDuringP47({ runKind: () => 'undo', stop, confirm: async () => false, log: () => {} });
    expect(ok).toBe(false);
    expect(stop).not.toHaveBeenCalled();
  });
});
