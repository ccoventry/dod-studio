import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// The guard with a stand-in Steam: `ipc.steamState` answers from `steam.states`,
// one a call, and the last one goes on for good.
const steam = vi.hoisted(() => ({ states: [] }));
const ipc = vi.hoisted(() => ({
  steamState: vi.fn(async () => (steam.states.length > 1 ? steam.states.shift() : steam.states[0])),
  startSteam: vi.fn(async () => {}),
}));
const themedConfirm = vi.hoisted(() => vi.fn(async () => true));
const waitToast = vi.hoisted(() => ({ remove: vi.fn() }));
const showToast = vi.hoisted(() => vi.fn(() => waitToast));

vi.mock('./ipc_bridge.js', () => ipc);
vi.mock('./themed_confirm.js', () => ({ themedConfirm }));
vi.mock('./toast.js', () => ({ showToast }));

const { ensureSteamReady } = await import('./steam_guard.js');
const { STRINGS } = await import('./strings.js');

const toasts = () => showToast.mock.calls.map(([text]) => text);

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
});
afterEach(() => vi.useRealTimers());

describe('ensureSteamReady', () => {
  it('stops waiting once Steam is closed at its sign-in window, and the next launch asks about Steam again', async () => {
    steam.states = ['not_running', 'not_running', 'signed_out', 'signed_out', 'not_running'];
    const first = ensureSteamReady();
    await vi.advanceTimersByTimeAsync(5000);
    expect(toasts()).toEqual([STRINGS.STEAM.WAITING_FOR_SIGN_IN]);

    await vi.advanceTimersByTimeAsync(10000);
    expect(await first).toBe(false);
    expect(toasts()).toEqual([STRINGS.STEAM.WAITING_FOR_SIGN_IN, STRINGS.STEAM.CLOSED_BEFORE_SIGN_IN]);
    expect(waitToast.remove).toHaveBeenCalledTimes(1);
    expect(themedConfirm).toHaveBeenCalledTimes(1);

    themedConfirm.mockResolvedValueOnce(false);
    expect(await ensureSteamReady()).toBe(false);
    expect(themedConfirm).toHaveBeenCalledTimes(2);
    expect(toasts()).not.toContain(STRINGS.STEAM.STILL_WAITING);
  });

  it('stops waiting for a Steam that was open but signed out, too', async () => {
    steam.states = ['signed_out', 'not_running'];
    const launch = ensureSteamReady();
    await vi.advanceTimersByTimeAsync(10000);
    expect(await launch).toBe(false);
    expect(themedConfirm).not.toHaveBeenCalled();
    expect(toasts()).toContain(STRINGS.STEAM.CLOSED_BEFORE_SIGN_IN);
  });

  it('gives a Steam it only just started longer than that to show up', async () => {
    steam.states = [...Array(31).fill('not_running'), 'signed_out', 'ready'];
    const launch = ensureSteamReady();
    await vi.advanceTimersByTimeAsync(32000);
    expect(await launch).toBe(true);
    expect(toasts()).toEqual([STRINGS.STEAM.WAITING_FOR_SIGN_IN]);
  });

  it('carries the launch on once Steam has signed in', async () => {
    steam.states = ['not_running', 'not_running', 'signed_out', 'not_running', 'signed_out', 'ready'];
    const launch = ensureSteamReady();
    await vi.advanceTimersByTimeAsync(5000);
    expect(await launch).toBe(true);
    expect(toasts()).toEqual([STRINGS.STEAM.WAITING_FOR_SIGN_IN]);
  });
});
