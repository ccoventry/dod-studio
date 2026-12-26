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

  // A repair of a cut-off demo closed its last map on a frame stamped 0 s:
  // it has no length to go by, so it isn't ticked off as short (#2368).
  it('is unknown when there is no segment or its end reads before its start', () => {
    expect(mapLength(undefined)).toBeNull();
    expect(mapLength(seg(390, 0))).toBeNull();
  });
});
