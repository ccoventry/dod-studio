import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', async (importOriginal) => ({ ...(await importOriginal()), logFrontendEvent: vi.fn() }));

const { attentionItems, barCounts, countByKind, sectionsOf, signature, KIND } = await import('./queue_attention_logic.js');

const cache = (answers = {}) => ({ last: (path) => answers[path] ?? null });
const demo = (name, extra = {}) => ({ path: `C:/d/${name}`, name, file_key: name, ...extra });
const run = (demos, { offers = [], dismissed = new Set(), split = cache(), repairable = cache() } = {}) =>
  attentionItems({ demos, offers, dismissed, split, repairable });

describe('the needs-attention panel rows', () => {
  it('lists nothing for a whole demo', () => {
    expect(run([demo('a.dem', { signon_maps: ['dod_anzio'] })])).toEqual([]);
  });

  it('lists a two-map demo for Split until it is split', () => {
    const d = demo('a.dem', { signon_maps: ['dod_anzio', 'dod_avalanche'] });
    expect(run([d]).map((i) => i.kind)).toEqual([KIND.SPLIT]);
    expect(run([d], { split: cache({ [d.path]: { split: true, files: [] } }) })).toEqual([]);
  });

  it('lists a damaged demo for Repair, not for Split, and not once repair is known to be no use', () => {
    const d = demo('b.dem', { signon_maps: ['dod_anzio', 'dod_avalanche'], damage: { read_up_to_secs: 90 } });
    expect(run([d]).map((i) => i.kind)).toEqual([KIND.REPAIR]);
    expect(run([d], { repairable: cache({ [d.path]: false }) })).toEqual([]);
  });

  it('lists a demo with no camera data', () => {
    expect(run([demo('c.dem', { no_camera_data: true })]).map((i) => i.kind)).toEqual([KIND.CAMERA]);
  });

  it('lists a demo with two problems once for each', () => {
    const d = demo('c.dem', { no_camera_data: true, signon_maps: ['a', 'b'] });
    expect(run([d]).map((i) => i.kind)).toEqual([KIND.SPLIT, KIND.CAMERA]);
  });

  it('lists no Repair once the demo is split already', () => {
    const d = demo('b.dem', { signon_maps: ['dod_anzio', 'dod_avalanche'], damage: { read_up_to_secs: 90 } });
    expect(run([d], { split: cache({ [d.path]: { split: true, files: [] } }) })).toEqual([]);
  });

  it('skips a missing demo', () => {
    expect(run([demo('m.dem', { missing: true, no_camera_data: true })])).toEqual([]);
  });

  it('skips a dismissed row', () => {
    const d = demo('c.dem', { no_camera_data: true });
    expect(run([d], { dismissed: new Set([`camera|${d.path}`]) })).toEqual([]);
  });

  it('puts the group offers first, named by their demos', () => {
    const a = demo('a.dem');
    const b = demo('b.dem');
    const set = { keys: ['a.dem', 'b.dem'], demos: [a, b], half: {} };
    const items = run([demo('c.dem', { no_camera_data: true })], { offers: [set] });
    expect(items.map((i) => i.kind)).toEqual([KIND.GROUP, KIND.CAMERA]);
    expect(items[0].demos).toEqual([a, b]);
  });

  it('counts by kind', () => {
    const items = run([demo('c.dem', { no_camera_data: true }), demo('d.dem', { no_camera_data: true })]);
    expect(countByKind(items)).toEqual({ camera: 2 });
  });

  it('changes its signature with the rows', () => {
    const items = run([demo('c.dem', { no_camera_data: true }), demo('d.dem', { no_camera_data: true })]);
    expect(signature(items)).not.toBe(signature(items.slice(1)));
  });
});

describe('the bar and the window sections', () => {
  const cam = (name) => demo(name, { no_camera_data: true });

  it('counts each demo once across its rows and the map problems', () => {
    const d = demo('c.dem', { no_camera_data: true, signon_maps: ['a', 'b'] });
    const items = run([d, cam('e.dem')]);
    const maps = [{ demoPaths: [d.path, 'C:/d/x.dem'] }];
    expect(barCounts(items, maps)).toEqual({
      demos: 3, total: 4, counts: { maps: 1, split: 1, repair: 0, group: 0, camera: 2 },
    });
  });

  it('has nothing to show when no row is left', () => {
    expect(barCounts([], []).total).toBe(0);
  });

  it('orders the sections two maps, damaged, groups, no camera and leaves empty ones out', () => {
    const items = run([cam('c.dem'), demo('b.dem', { signon_maps: ['a'], damage: { read_up_to_secs: 9 } }), demo('t.dem', { signon_maps: ['a', 'b'] })]);
    expect(sectionsOf(items).map((s) => s.kind)).toEqual([KIND.SPLIT, KIND.REPAIR, KIND.CAMERA]);
  });
});
