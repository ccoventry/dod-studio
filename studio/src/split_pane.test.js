import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));

const { mapLength } = await import('./split_pane.js');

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
