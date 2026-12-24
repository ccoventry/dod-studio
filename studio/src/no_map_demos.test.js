import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { isDamagedWithNoMap, leaveOutDemosWithNoMap } from './no_map_demos.js';
import { STRINGS } from './strings.js';

const DAMAGE = { frame_index: 3, byte_offset: 900, bytes_unread: 5000, reason: 'bad frame' };
const noMap = (name) => ({ name, path: `C:\\demos\\${name}`, damage: DAMAGE, signon_maps: [] });
const whole = (name) => ({ name, path: `C:\\demos\\${name}`, damage: null, signon_maps: ['dod_anzio'] });

describe('isDamagedWithNoMap', () => {
  it('is true for a damaged demo whose scan found no map', () => {
    expect(isDamagedWithNoMap(noMap('cut.dem'))).toBe(true);
  });

  it('is false for a damaged demo whose scan found its map', () => {
    expect(isDamagedWithNoMap({ ...noMap('cut.dem'), signon_maps: ['dod_flash'] })).toBe(false);
  });

  it('is false for a whole demo with an empty map list, which has no cause to be unloadable', () => {
    expect(isDamagedWithNoMap({ ...whole('a.dem'), signon_maps: [] })).toBe(false);
  });

  it('is false for a damaged demo scanned before the map list existed', () => {
    const { signon_maps: _left, ...old } = noMap('old.dem');
    expect(isDamagedWithNoMap(old)).toBe(false);
  });
});

describe('leaveOutDemosWithNoMap', () => {
  it('keeps every demo and says nothing when none is damaged before its map', () => {
    const toast = vi.fn();
    const log = vi.fn();
    const picked = [whole('a.dem'), { ...noMap('b.dem'), signon_maps: ['dod_avalanche'] }];
    expect(leaveOutDemosWithNoMap(picked, { toast, log })).toEqual(picked);
    expect(toast).not.toHaveBeenCalled();
    expect(log).not.toHaveBeenCalled();
  });

  it('leaves out a demo damaged before its map and names it in a warning toast only, which toast.js logs', () => {
    const toast = vi.fn();
    const log = vi.fn();
    const a = whole('a.dem');
    const c = whole('c.dem');
    expect(leaveOutDemosWithNoMap([a, noMap('cut.dem'), c], { toast, log })).toEqual([a, c]);
    const line = STRINGS.NO_MAP_DEMOS.leftOut(['cut.dem']);
    expect(line).toContain('cut.dem');
    expect(toast).toHaveBeenCalledWith(line, 'warning', 12000);
    expect(log).not.toHaveBeenCalled();
  });

  it('logs the names but does not toast them when it leaves out every picked demo, the refusal being the message', () => {
    const toast = vi.fn();
    const log = vi.fn();
    expect(leaveOutDemosWithNoMap([noMap('x.dem'), noMap('y.dem')], { toast, log })).toEqual([]);
    expect(log).toHaveBeenCalledWith(STRINGS.NO_MAP_DEMOS.leftOut(['x.dem', 'y.dem']));
    expect(toast).not.toHaveBeenCalled();
  });

  it('takes no picked demos as none', () => {
    expect(leaveOutDemosWithNoMap(undefined, { toast: vi.fn(), log: vi.fn() })).toEqual([]);
  });

  it('names only the demos an earlier pass did not (the queue read again after Repair first, #1983)', () => {
    const [toast, log] = [vi.fn(), vi.fn()];
    const ok = { path: 'ok.dem', name: 'ok.dem', signon_maps: ['dod_anzio'] };
    const seen = noMap('seen.dem');
    expect(leaveOutDemosWithNoMap([ok, { ...seen }], { toast, log, named: [ok, seen] })).toEqual([ok]);
    expect(toast).not.toHaveBeenCalled();
    leaveOutDemosWithNoMap([ok, seen, noMap('new.dem')], { toast, log, named: [ok, seen] });
    expect(toast).toHaveBeenCalledTimes(1);
    expect(toast.mock.calls[0][0]).toContain('new.dem');
    expect(toast.mock.calls[0][0]).not.toContain('seen.dem');
    expect(log).not.toHaveBeenCalled();
  });
});

describe('the left-out line', () => {
  it('names one demo as it', () => {
    expect(STRINGS.NO_MAP_DEMOS.leftOut(['cut.dem'])).toBe(
      "Left out of the batch: cut.dem. It is damaged before its map starts, so the game can't load it.",
    );
  });

  it('names up to five demos and counts the rest', () => {
    const names = ['1.dem', '2.dem', '3.dem', '4.dem', '5.dem', '6.dem', '7.dem'];
    expect(STRINGS.NO_MAP_DEMOS.leftOut(names)).toBe(
      "Left out of the batch: 1.dem, 2.dem, 3.dem, 4.dem, 5.dem and 2 more. They are damaged before their map starts, so the game can't load them.",
    );
  });
});
