import { describe, it, expect, vi } from 'vitest';
import { createCrashedMaps } from './demos_crashed_maps.js';

const demo = (path, map_name, extra = {}) => ({ path, map_name, ...extra });
const crash = (map, count = 1) =>
  ({ demo_name: 'x.dem', map, cause: 'Too many models.', build: 'pre-Anniversary', count, last_unix_secs: 1_790_000_000 });
/** The backend: one answer per path on dod_donner. */
const backend = (list) => vi.fn(async (paths) =>
  list.filter((d) => paths.includes(d.path) && d.map_name.toLowerCase() === 'dod_donner').map(() => crash('dod_donner')));

describe('createCrashedMaps', () => {
  const list = [demo('a', 'dod_donner'), demo('b', 'DOD_Donner'), demo('c', 'dod_anzio'), demo('d', '')];

  it('asks about each map once and marks every demo on a crashed one', async () => {
    const ask = backend(list);
    const redraw = vi.fn();
    const crashed = createCrashedMaps({ redraw, ask });
    expect(crashed.chipFor(list[0])).toBe(null);
    await crashed.look(list);
    expect(ask.mock.calls).toEqual([[['a', 'c']]]);
    expect(redraw).toHaveBeenCalledTimes(1);
    expect(crashed.chipFor(list[0]).title).toContain('Too many models.');
    expect(crashed.chipFor(list[1])).toEqual(crashed.chipFor(list[0]));
    expect(crashed.chipFor(list[2])).toBe(null);
    expect(crashed.chipFor(list[3])).toBe(null);
    // The same demos again: nothing new to ask or draw.
    await crashed.look(list);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(redraw).toHaveBeenCalledTimes(1);
  });

  it('asks again when told to, for a crash since', async () => {
    const answers = [[], [crash('dod_anzio')]];
    const ask = vi.fn(async () => answers.shift());
    const redraw = vi.fn();
    const crashed = createCrashedMaps({ redraw, ask });
    await crashed.look([list[2]]);
    expect(crashed.chipFor(list[2])).toBe(null);
    await crashed.look([list[2]], { again: true });
    expect(crashed.chipFor(list[2]).text).toBe('Map crashed before');
    expect(redraw).toHaveBeenCalledTimes(1);
  });

  it('names every cause a map has crashed with', async () => {
    const ask = async () => [crash('dod_anzio'), { ...crash('dod_anzio'), cause: 'Out of memory.' }];
    const crashed = createCrashedMaps({ redraw: () => {}, ask });
    await crashed.look([list[2]]);
    expect(crashed.chipFor(list[2]).title).toMatch(/Too many models\.[^]*\n[^]*Out of memory\./);
  });

  it('asks with a demo that is there, and shows no chip when it can\'t be answered', async () => {
    const gone = demo('gone', 'dod_donner', { missing: true });
    const ask = vi.fn(async () => { throw new Error('no backend'); });
    const redraw = vi.fn();
    const crashed = createCrashedMaps({ redraw, ask });
    await crashed.look([gone]);
    expect(ask).not.toHaveBeenCalled();
    await crashed.look([gone, list[0]]);
    expect(ask).toHaveBeenCalledWith(['a']);
    expect(crashed.chipFor(gone)).toBe(null);
    expect(redraw).not.toHaveBeenCalled();
  });
});
