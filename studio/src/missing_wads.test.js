import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ demoMissingWads: vi.fn(), fetchMissingWads: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { confirmMissingWads, fetchWads, leaveOutOfReview, onWadsArrived, showErrorBox } from './missing_wads.js';
import { STRINGS } from './strings.js';

const found = (demoName, mapName, wads) => ({ demoPath: `C:/d/${demoName}`, demoName, mapName, wads });
const anjou = [found('k4.dem', 'dod_anjou_a5', ['anjou2.wad'])];

describe('the ask before Launch Preview and a capture batch (#1592)', () => {
  it('asks nothing when every map has its WADs', async () => {
    const confirm = vi.fn();
    expect(await confirmMissingWads(['a'], 'C:/g/hl.exe', { find: async () => [], confirm })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('never blocks a launch on a failed check, nor checks without a game path', async () => {
    const confirm = vi.fn();
    const find = vi.fn(async () => {
      throw new Error('boom');
    });
    expect(await confirmMissingWads(['a'], 'C:/g/hl.exe', { find, confirm })).toBe(true);
    expect(await confirmMissingWads(['a'], '', { find, confirm })).toBe(true);
    expect(find).toHaveBeenCalledTimes(1);
  });

  it('names the map, its WAD and its demos, and gets the WADs before going on', async () => {
    const confirm = vi.fn(async () => 'get');
    const get = vi.fn(async () => []);
    expect(await confirmMissingWads(['C:/d/k4.dem'], 'C:/g/hl.exe', { find: async () => anjou, confirm, get })).toBe(true);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(STRINGS.MAP_WADS.MESSAGE);
    expect(options.details).toEqual([{ primary: 'dod_anjou_a5', secondary: 'Needs anjou2.wad: k4.dem' }]);
    expect(get).toHaveBeenCalledWith(['anjou2.wad'], 'C:/g/hl.exe');
  });

  it('stops when a WAD could not be got, or when the ask was cancelled', async () => {
    const get = vi.fn(async () => ['anjou2.wad']);
    expect(await confirmMissingWads(['x'], 'g', { find: async () => anjou, confirm: async () => 'get', get })).toBe(false);
    expect(await confirmMissingWads(['x'], 'g', { find: async () => anjou, confirm: async () => false, get })).toBe(false);
  });

  it('goes on without getting anything when the user says go on anyway', async () => {
    const get = vi.fn();
    expect(await confirmMissingWads(['x'], 'g', { find: async () => anjou, confirm: async () => 'anyway', get })).toBe(true);
    expect(get).not.toHaveBeenCalled();
  });
});

describe('Review leaving out a demo whose map lacks a WAD (#1592)', () => {
  it('returns the demos to leave out, logs and toasts a line naming them, and offers the WADs', async () => {
    const toast = vi.fn();
    const log = vi.fn();
    const get = vi.fn();
    const left = await leaveOutOfReview(['C:/d/k4.dem', 'C:/d/ok.dem'], 'C:/g/hl.exe', { find: async () => anjou, toast, log, get });
    expect([...left]).toEqual(['C:/d/k4.dem']);
    const line = STRINGS.MAP_WADS.reviewLeftOut('k4.dem', 'dod_anjou_a5', ['anjou2.wad']);
    expect(log).toHaveBeenCalledWith(line);
    const [message, type, , options] = toast.mock.calls[0];
    expect(message).toBe(line);
    expect(type).toBe('warning');
    options.action.onClick();
    expect(get).toHaveBeenCalledWith(['anjou2.wad'], 'C:/g/hl.exe');
  });

  it('leaves nothing out, quietly, when every map has its WADs', async () => {
    const toast = vi.fn();
    const left = await leaveOutOfReview(['a'], 'g', { find: async () => [], toast });
    expect(left.size).toBe(0);
    expect(toast).not.toHaveBeenCalled();
  });
});

describe("the game's error box (#1592)", () => {
  it('names the missing WAD and offers to get it', () => {
    const toast = vi.fn();
    const get = vi.fn();
    expect(showErrorBox("Fatal Error: WARNING: couldn't open anjou2.wad", () => 'C:/g/hl.exe', { toast, get })).toBe(true);
    const [message, , , options] = toast.mock.calls[0];
    expect(message).toBe(STRINGS.MAP_WADS.errorBoxToast('anjou2.wad'));
    expect(options.action.label).toBe(STRINGS.MAP_WADS.getOne('anjou2.wad'));
    options.action.onClick();
    expect(get).toHaveBeenCalledWith(['anjou2.wad'], 'C:/g/hl.exe');
  });

  it('reads the game path when the button is clicked, not when the box shows', () => {
    const toast = vi.fn();
    const get = vi.fn();
    let path = 'C:/g1/hl.exe';
    showErrorBox("Fatal Error: WARNING: couldn't open anjou2.wad", () => path, { toast, get });
    path = 'C:/g2/hl.exe';
    toast.mock.calls[0][3].action.onClick();
    expect(get).toHaveBeenCalledWith(['anjou2.wad'], 'C:/g2/hl.exe');
  });

  it('shows any other box as it is', () => {
    const toast = vi.fn();
    expect(showErrorBox('Fatal Error: something else', () => 'C:/g/hl.exe', { toast })).toBe(false);
    expect(toast).toHaveBeenCalledWith('Fatal Error: something else', 'error', 15000);
  });
});

describe('getting the WADs (#1592)', () => {
  it('answers the WADs still missing and toasts each outcome', async () => {
    const toast = vi.fn();
    globalThis.document = undefined;
    const get = vi.fn(async () => [
      { name: 'a.wad', source: 'copy', from: 'C:/pre/dod/a.wad', installedPath: 'C:/post/dod_addon/a.wad', error: null },
      { name: 'b.wad', source: null, error: 'not found' },
    ]);
    const arrived = vi.fn();
    const stop = onWadsArrived(arrived);
    expect(await fetchWads(['a.wad', 'b.wad'], 'C:/g/hl.exe', { get, toast })).toEqual(['b.wad']);
    stop();
    expect(toast).toHaveBeenCalledWith(STRINGS.MAP_WADS.gotToast('a.wad', 'copy'), 'success');
    expect(toast).toHaveBeenCalledWith(STRINGS.MAP_WADS.failedToast('b.wad', 'not found'), 'error', 10000);
    // The banner hears which arrived, whoever asked (#1594 review).
    expect(arrived).toHaveBeenCalledWith(['a.wad']);
  });

  it('runs one download at a time', async () => {
    let release;
    const order = [];
    const first = vi.fn(() => new Promise((resolve) => {
      release = () => resolve([{ name: 'a.wad', source: 'mirror' }]);
    }));
    const second = vi.fn(async () => {
      order.push('second');
      return [{ name: 'a.wad', source: 'alreadyThere' }];
    });
    const a = fetchWads(['a.wad'], 'g', { get: first, toast: vi.fn() });
    const b = fetchWads(['a.wad'], 'g', { get: second, toast: vi.fn() });
    await Promise.resolve();
    expect(second).not.toHaveBeenCalled();
    order.push('first');
    release();
    await Promise.all([a, b]);
    expect(order).toEqual(['first', 'second']);
  });
});

describe('cancelling Get WADs (#1616)', () => {
  it('tells the backend the job it started, and says once that the rest were left out', async () => {
    globalThis.document = undefined;
    const toast = vi.fn();
    const cancel = vi.fn();
    let finish;
    const get = vi.fn((wads, gamePath, job) => new Promise((resolve) => {
      finish = () => resolve([
        { name: 'a.wad', source: 'mirror', error: null, cancelled: false },
        { name: 'b.wad', source: null, error: 'cancelled', cancelled: true },
      ]);
      expect(job).toBeGreaterThan(0);
    }));
    const abort = new AbortController();
    const done = fetchWads(['a.wad', 'b.wad'], 'g', { get, toast, cancel, signal: abort.signal });
    await vi.waitFor(() => expect(get).toHaveBeenCalled());
    abort.abort();
    abort.abort();
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(cancel).toHaveBeenCalledWith(get.mock.calls[0][2]);
    finish();
    expect(await done).toEqual(['b.wad']);
    expect(toast).toHaveBeenCalledWith(STRINGS.MAP_WADS.gotToast('a.wad', 'mirror'), 'success');
    expect(toast).toHaveBeenCalledWith(STRINGS.MAP_WADS.cancelledToast(['b.wad']), 'info');
    expect(toast).not.toHaveBeenCalledWith(expect.stringContaining('Could not get'), 'error', expect.anything());
  });

  it('never starts a download whose signal fired while it waited its turn', async () => {
    globalThis.document = undefined;
    let release;
    const first = vi.fn(() => new Promise((resolve) => {
      release = () => resolve([{ name: 'a.wad', source: 'mirror' }]);
    }));
    const second = vi.fn(async () => []);
    const abort = new AbortController();
    const a = fetchWads(['a.wad'], 'g', { get: first, toast: vi.fn(), cancel: vi.fn() });
    const b = fetchWads(['b.wad'], 'g', { get: second, toast: vi.fn(), cancel: vi.fn(), signal: abort.signal });
    abort.abort();
    await vi.waitFor(() => expect(first).toHaveBeenCalled());
    release();
    await a;
    expect(await b).toEqual(['b.wad']);
    expect(second).not.toHaveBeenCalled();
  });

  it('gives each download its own job id', async () => {
    globalThis.document = undefined;
    const jobs = [];
    const get = vi.fn(async (wads, gamePath, job) => {
      jobs.push(job);
      return [];
    });
    await fetchWads(['a.wad'], 'g', { get, toast: vi.fn(), cancel: vi.fn() });
    await fetchWads(['a.wad'], 'g', { get, toast: vi.fn(), cancel: vi.fn() });
    expect(jobs[0]).not.toEqual(jobs[1]);
  });
});

describe('a Get WADs waiting its turn (#1641 review)', () => {
  it('answers its signal at once, while the download ahead of it still runs', async () => {
    globalThis.document = undefined;
    let release;
    const first = vi.fn(() => new Promise((resolve) => {
      release = () => resolve([{ name: 'a.wad', source: 'mirror' }]);
    }));
    const second = vi.fn(async () => []);
    const abort = new AbortController();
    const a = fetchWads(['a.wad'], 'g', { get: first, toast: vi.fn(), cancel: vi.fn() });
    await vi.waitFor(() => expect(first).toHaveBeenCalled());
    const b = fetchWads(['b.wad'], 'g', { get: second, toast: vi.fn(), cancel: vi.fn(), signal: abort.signal });
    abort.abort();
    expect(await b).toEqual(['b.wad']);
    expect(second).not.toHaveBeenCalled();
    release();
    await a;
  });
});
