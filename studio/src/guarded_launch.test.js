// guarded_launch.js: a launch waits for the answer about the game that is
// already open, and Cancel or Esc drops it, also while the game closes.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

const killEngineProcesses = vi.fn(async () => {});
vi.mock('./ipc_bridge.js', () => ({ killEngineProcesses: (...args) => killEngineProcesses(...args) }));

/** A page element with the parts the window's code uses. */
function fakeElement({ box = null } = {}) {
  const listeners = {};
  const el = {
    style: { display: 'none' },
    dataset: {},
    isConnected: true,
    addEventListener: (type, fn) => { listeners[type] = fn; },
    click: () => (el.disabled ? undefined : listeners.click()),
    querySelector: () => box,
    contains: (other) => other === el || other === box,
    getClientRects: () => (el.style.display === 'none' ? [] : [{}]),
    focus: () => { document.activeElement = el; },
  };
  return el;
}

const box = fakeElement();
const modal = fakeElement({ box });
const force = fakeElement();
const cancel = fakeElement();
const launchButton = fakeElement();
launchButton.style.display = '';
const els = { '#process-detector-modal': modal, '#process-modal-force-relaunch-btn': force, '#process-modal-cancel-btn': cancel };
let onKeydown;
globalThis.document = {
  activeElement: null,
  body: fakeElement(),
  querySelector: (sel) => els[sel] ?? null,
  querySelectorAll: () => [modal],
  addEventListener: (type, fn) => { onKeydown = fn; },
};
globalThis.getComputedStyle = () => ({ zIndex: '1000' });
const { requestProcessGuardedLaunch, startGuardedLaunch } = await import('./guarded_launch.js');
startGuardedLaunch();
const pressEsc = () => onKeydown({ key: 'Escape', repeat: false, defaultPrevented: false, stopImmediatePropagation: () => {} });

describe('a launch while the game is already open', () => {
  let run;
  beforeEach(() => {
    vi.useFakeTimers();
    killEngineProcesses.mockClear();
    run = vi.fn();
    launchButton.focus();
    requestProcessGuardedLaunch(run);
  });
  afterEach(() => vi.useRealTimers());

  it('holds the keyboard in its window, and Force Relaunch closes the game and runs it', async () => {
    expect(document.activeElement).toBe(box);
    force.click();
    expect(run).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1000);
    expect(killEngineProcesses).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledTimes(1);
    expect(modal.style.display).toBe('none');
    expect(document.activeElement).toBe(launchButton);
  });

  it.each([['Cancel', () => cancel.click()], ['Esc', pressEsc]])('%s drops it and gives the focus back (#2273)', async (_, answer) => {
    answer();
    expect(modal.style.display).toBe('none');
    expect(document.activeElement).toBe(launchButton);
    force.click(); // what a press that was already on its way does
    await vi.advanceTimersByTimeAsync(1000);
    expect(killEngineProcesses).not.toHaveBeenCalled();
    expect(run).not.toHaveBeenCalled();
  });

  it('gives the focus back to the button named, which its own checks greyed out (#2273)', () => {
    cancel.click();
    document.activeElement = document.body;
    requestProcessGuardedLaunch(run, { button: launchButton });
    cancel.click();
    expect(document.activeElement).toBe(launchButton);
  });

  it('cancelled while the game closes, it does not start (#2273)', async () => {
    force.click();
    pressEsc();
    await vi.advanceTimersByTimeAsync(1000);
    expect(run).not.toHaveBeenCalled();
    expect(force.disabled).toBe(false);
  });
});
