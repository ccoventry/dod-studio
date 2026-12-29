import { describe, it, expect, vi, beforeEach } from 'vitest';
import {
  holdWork, isEnding, resetRunningWork, runningWork, saveBeforeEnd, saveTyped, setEnding, trackCommand, watchWork,
} from './running_work.js';

const kinds = () => runningWork().map(({ kind }) => kind);

beforeEach(resetRunningWork);

describe('the list of running work', () => {
  it('has a backend call that is work until it answers', async () => {
    let answer;
    const send = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
    const call = trackCommand(send, 'repair_demo_cmd', { path: 'D:\\demos\\one.dem' });
    expect(send).toHaveBeenCalledWith('repair_demo_cmd', { path: 'D:\\demos\\one.dem' });
    expect(runningWork()).toMatchObject([{ kind: 'repair', name: 'one.dem' }]);
    answer('repaired');
    expect(await call).toBe('repaired');
    expect(kinds()).toEqual([]);
  });

  it('drops a call that fails, and leaves the error to its caller', async () => {
    const call = trackCommand(async () => { throw new Error('disk full'); }, 'hd_build', { job: 3 });
    expect(kinds()).toEqual(['hdBuild']);
    await expect(call).rejects.toThrow('disk full');
    expect(kinds()).toEqual([]);
  });

  it('passes on everything the call was made with, the options with its headers too', async () => {
    const send = vi.fn(async () => 'saved');
    const sent = [new Uint8Array(4), { headers: { 'x-overview': 'dod_anzio' } }];
    for (const command of ['overview_export_hd', 'get_settings']) {
      await trackCommand(send, command, ...sent);
      expect(send).toHaveBeenLastCalledWith(command, ...sent);
    }
  });

  it('drops a call that throws before it is sent', async () => {
    await expect(trackCommand(() => { throw new Error('no bridge'); }, 'hd_build', {})).rejects.toThrow('no bridge');
    expect(kinds()).toEqual([]);
  });

  it('counts work whose flag cannot be read as not running, so Studio can close', () => {
    const told = vi.spyOn(console, 'error').mockImplementation(() => {});
    watchWork('review', () => { throw new Error('no page'); });
    watchWork('split', () => true);
    expect(kinds()).toEqual(['split']);
    // The wait before Studio ends looks ten times a second: logged once.
    expect(kinds()).toEqual(['split']);
    expect(told).toHaveBeenCalledTimes(1);
    told.mockRestore();
  });

  it('leaves out a call that is no work', () => {
    trackCommand(() => new Promise(() => {}), 'get_settings');
    expect(kinds()).toEqual([]);
  });

  it("stops a call with its own cancel command, for that call's demo, scan or job", () => {
    const send = vi.fn(() => new Promise(() => {}));
    trackCommand(send, 'scan_directory', { scanId: 7, paths: ['D:\\demos'] });
    trackCommand(send, 'split_demo_maps', { path: 'D:\\two.dem', keep: [0] });
    trackCommand(send, 'download_map', { mapName: 'dod_anzio', job: 'j1' });
    trackCommand(send, 'start_movie_copy', { name: 'movie' });
    runningWork().forEach((entry) => entry.stop());
    expect(send.mock.calls.slice(4)).toEqual([
      ['cancel_scan', { scanId: 7 }], ['cancel_demo_split', { path: 'D:\\two.dem' }],
      ['cancel_map_download', { job: 'j1' }], ['cancel_movie_copy', undefined],
    ]);
  });

  it('has held work until its end is called, and watched work while it says it runs', () => {
    const end = holdWork('split', { name: 'three.dem' });
    let reviewing = false;
    watchWork('review', () => reviewing);
    expect(kinds()).toEqual(['split']);
    reviewing = true;
    expect(kinds()).toEqual(['split', 'review']);
    end();
    reviewing = false;
    expect(kinds()).toEqual([]);
  });

  it('refuses a kind it has no words for', () => {
    expect(() => holdWork('laundry')).toThrow(/laundry/);
    expect(() => watchWork('laundry', () => true)).toThrow(/laundry/);
  });
});

describe('what was typed when Studio ends', () => {
  it('leaves the focused field first, then saves what waits, and a failed save stops nothing', async () => {
    const order = [];
    vi.stubGlobal('document', { activeElement: { blur: () => order.push('blur') } });
    saveBeforeEnd(() => { throw new Error('no folder'); });
    saveBeforeEnd(async () => { order.push('overview'); });
    await saveTyped();
    vi.unstubAllGlobals();
    expect(order).toEqual(['blur', 'overview']);
  });
});

it('says when Studio is on its way out', () => {
  expect(isEnding()).toBe(false);
  setEnding(true);
  expect(isEnding()).toBe(true);
});
