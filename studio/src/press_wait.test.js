import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createPressWait } from './press_wait.js';

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

function setUp() {
  const target = new EventTarget();
  const pressOver = createPressWait(target, { limitMs: 1000 });
  const fire = (type) => target.dispatchEvent(new Event(type));
  const waiting = () => {
    const state = { over: false };
    pressOver().then(() => { state.over = true; });
    return state;
  };
  return { fire, waiting };
}

describe('pressOver', () => {
  it('is over at once when nothing is pressed', async () => {
    const { fire, waiting } = setUp();
    fire('pointerdown');
    fire('pointerup');
    const state = waiting();
    await Promise.resolve();
    await Promise.resolve();
    expect(state.over).toBe(true);
  });

  it.each([['pointerup'], ['pointercancel']])('waits for %s, and lets the click run first', async (end) => {
    const { fire, waiting } = setUp();
    fire('pointerdown');
    const state = waiting();
    await vi.advanceTimersByTimeAsync(500);
    expect(state.over).toBe(false);
    fire(end);
    await Promise.resolve();
    expect(state.over).toBe(false);
    await vi.advanceTimersByTimeAsync(0);
    expect(state.over).toBe(true);
  });

  it('gives up on a release that got lost', async () => {
    const { fire, waiting } = setUp();
    fire('pointerdown');
    const state = waiting();
    await vi.advanceTimersByTimeAsync(1000);
    expect(state.over).toBe(true);
  });
});
