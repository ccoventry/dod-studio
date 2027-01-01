import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));

const { everyMapSplit, mapLength } = await import('./split_pane.js');

const seg = (start, end) => ({ index: 1, map: 'dod_anzio', start_seconds: start, end_seconds: end });

// The Split Maps tab's Length column and its ticks.
describe('a map\'s length', () => {
  it('is its end less its start', () => {
    expect(mapLength(seg(390, 546))).toBe(156);
    expect(mapLength(seg(390, 390))).toBe(0);
  });

  // Native reads a repaired demo's last map to the frame before a closing
  // frame stamped 0 s, so its real length decides its tick (#2368). Only a
  // map with no segment has no length; an end read before its start isn't
  // kept ticked on trust, as it could be a stub that can't be cut out.
  it('is unknown only when there is no segment', () => {
    expect(mapLength(undefined)).toBeNull();
    expect(mapLength(seg(390, 0))).toBeLessThan(60);
  });
});

// The demo's "Already split" chip and the footer's count (part of #2273).
describe('a demo is split', () => {
  it('when every map of a minute or more has its piece', () => {
    expect(everyMapSplit(['a.dem', 'b.dem'], [300, 1200])).toBe(true);
    expect(everyMapSplit(['a.dem', null], [300, 12])).toBe(true);
    expect(everyMapSplit(['a.dem', null], [300, 1200])).toBe(false);
    expect(everyMapSplit(undefined, [300, 1200])).toBe(false);
  });

  it('not while a map without a piece has no known length', () => {
    expect(everyMapSplit(['a.dem', null], [null, null])).toBe(false);
    expect(everyMapSplit(['a.dem', 'b.dem'], [null, null])).toBe(true);
  });

  it('only with every piece when all its maps are under a minute, as a split then keeps them all', () => {
    expect(everyMapSplit(['a.dem', null], [20, 12])).toBe(false);
    expect(everyMapSplit(['a.dem', 'b.dem'], [20, 12])).toBe(true);
  });
});
