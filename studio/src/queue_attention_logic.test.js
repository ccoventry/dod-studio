import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', async (importOriginal) => ({ ...(await importOriginal()), logFrontendEvent: vi.fn() }));

const { attentionItems, countByKind, signature, KIND } = await import('./queue_attention_logic.js');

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

  it('lists a demo with no camera data, and a demo with two problems twice', () => {
    const d = demo('c.dem', { no_camera_data: true, signon_maps: ['a', 'b'] });
    expect(run([d]).map((i) => i.kind)).toEqual([KIND.SPLIT, KIND.CAMERA]);
  });

  it('skips a missing demo and a dismissed row', () => {
    const gone = demo('m.dem', { missing: true, no_camera_data: true });
    const d = demo('c.dem', { no_camera_data: true });
    expect(run([gone])).toEqual([]);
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

  it('counts by kind and changes its signature with the rows', () => {
    const items = run([demo('c.dem', { no_camera_data: true }), demo('d.dem', { no_camera_data: true })]);
    expect(countByKind(items)).toEqual({ camera: 2 });
    expect(signature(items)).not.toBe(signature(items.slice(1)));
  });
});
