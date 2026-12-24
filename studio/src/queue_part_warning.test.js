import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({}));
vi.mock('./split_status.js', () => ({
  splitStatus: { last: () => null },
  isAlreadySplit: (status) => status?.split === true,
}));
vi.mock('./repair_status.js', () => ({
  repairableStatus: { last: () => null },
  offersRepair: (demo, answer) => demo?.damage != null && answer !== false,
}));

const { partNeedsALook } = await import('./queue_part_warning.js');

const none = { last: () => null };
const split = { last: () => ({ split: true }) };
const beyondRepair = { last: () => false };
const ok = { path: 'C:/d/a.dem', name: 'a.dem' };

describe('partNeedsALook (#1646 review B7)', () => {
  it('is false for a demo with nothing to show', () => {
    expect(partNeedsALook(ok, { split: none, repairable: none })).toBe(false);
  });

  it('is true for a missing demo', () => {
    expect(partNeedsALook({ ...ok, missing: true }, { split: none, repairable: none })).toBe(true);
  });

  it('is true for a demo with several maps not split yet, false once split', () => {
    const multi = { ...ok, signon_maps: ['dod_anzio', 'dod_avalanche'] };
    expect(partNeedsALook(multi, { split: none, repairable: none })).toBe(true);
    expect(partNeedsALook(multi, { split, repairable: none })).toBe(false);
  });

  it('is true for a damaged demo with a repair on offer, false when repaired and split or beyond repair', () => {
    const damaged = { ...ok, damage: { read_up_to_secs: 300 } };
    expect(partNeedsALook(damaged, { split: none, repairable: none })).toBe(true);
    expect(partNeedsALook(damaged, { split, repairable: none })).toBe(false);
    expect(partNeedsALook(damaged, { split: none, repairable: beyondRepair })).toBe(false);
  });
});

describe('partNeedsALook: the badges without a status check', () => {
  it('is true for a demo with no camera data', () => {
    expect(partNeedsALook({ ...ok, no_camera_data: true }, { split: none, repairable: none })).toBe(true);
  });

  it('is true for a demo over the entity limit', () => {
    expect(partNeedsALook({ ...ok, peak_packet_entities: 100000 }, { split: none, repairable: none })).toBe(true);
  });
});
