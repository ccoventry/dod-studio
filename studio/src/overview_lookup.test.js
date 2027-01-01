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

  it("keeps a picture asked for before another demo's look ended with none", async () => {
    let endFirst;
    const load = vi.fn((_game, demo) => (demo === 'a.dem' ? new Promise((resolve) => { endFirst = resolve; }) : Promise.resolve(PICTURE)));
    const lookup = createOverviewLookup(load);
    const first = lookup.of('D:/hl.exe', 'a.dem', 'dod_x');
    await lookup.of('D:/hl.exe', 'b.dem', 'dod_anzio');
    endFirst(null);
    await first;
    await lookup.of('D:/hl.exe', 'b.dem', 'dod_anzio');
    expect(load.mock.calls.map((c) => c[1])).toEqual(['a.dem', 'b.dem']);
  });
});
