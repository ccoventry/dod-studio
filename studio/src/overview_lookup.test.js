import { describe, it, expect, vi } from 'vitest';
import { createOverviewLookup } from './overview_lookup.js';

const PICTURE = { image_data_url: 'data:' };

describe('the Kill Map picture lookup', () => {
  it('reads a picture once', async () => {
    const load = vi.fn(async () => PICTURE);
    const lookup = createOverviewLookup(load);
    expect(await lookup.of('D:/hl.exe', 'a.dem', 'dod_anzio')).toBe(PICTURE);
    expect(await lookup.of('D:/hl.exe', 'a.dem', 'dod_anzio')).toBe(PICTURE);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('looks again after finding none, and when the game path changes', async () => {
    const answers = [null, PICTURE, null];
    const load = vi.fn(async () => answers.shift());
    const lookup = createOverviewLookup(load);
    expect(await lookup.of('D:/hl.exe', 'a.dem', 'dod_anzio')).toBeNull();
    expect(await lookup.of('D:/hl.exe', 'a.dem', 'dod_anzio')).toBe(PICTURE);
    expect(await lookup.of('E:/hl.exe', 'a.dem', 'dod_anzio')).toBeNull();
    expect(load.mock.calls.map((c) => c[0])).toEqual(['D:/hl.exe', 'D:/hl.exe', 'E:/hl.exe']);
  });
});
