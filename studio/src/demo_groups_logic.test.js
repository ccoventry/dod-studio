import { describe, it, expect } from 'vitest';
import {
  DECISION, decisionsToSave, foundSetOf, groupOf, isSetWhole, normalizeDemoGroups, reconcile, setId,
  setsToOffer, splitSets, withDecision,
} from './demo_groups_logic.js';

const demo = (n, extra = {}) => ({ path: `C:/demos/p${n}.dem`, name: `p${n}.dem`, file_key: `100${n}-abc${n}`, ...extra });
const key = (n) => `100${n}-abc${n}`;
const half = (...ns) => ({
  paths: ns.map((n) => `C:/demos/p${n}.dem`), map: 'dod_saints2_b2', recorder_name: 'stealth',
  server: 'K@R - Atlanta', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
});
const grouped = (...ns) => ({ keys: ns.map(key), paths: ns.map((n) => `C:/demos/p${n}.dem`) });

describe('setId', () => {
  it('is the same for the same keys in any order', () => {
    expect(setId(['b', 'a', 'c'])).toBe(setId(['c', 'b', 'a']));
    expect(setId(['a', 'b'])).not.toBe(setId(['a', 'c']));
  });
});

describe('normalizeDemoGroups', () => {
  it('reads nothing decided from a project without it', () => {
    expect(normalizeDemoGroups(undefined)).toEqual([]);
    expect(normalizeDemoGroups(null)).toEqual([]);
    expect(normalizeDemoGroups({})).toEqual([]);
  });

  it('keeps well-formed entries, with their paths', () => {
    const raw = [
      { keys: ['a', 'b'], paths: ['C:/a.dem', 'C:/b.dem'], decision: 'grouped' },
      { keys: ['c', 'd', 'e'], paths: ['x', 'y', 'z'], decision: 'never' },
    ];
    expect(normalizeDemoGroups(raw)).toEqual(raw);
  });

  it('reads paths that do not match the keys as none', () => {
    expect(normalizeDemoGroups([{ keys: ['a', 'b'], paths: ['x'], decision: 'grouped' }]))
      .toEqual([{ keys: ['a', 'b'], paths: [], decision: 'grouped' }]);
  });

  it('drops an unknown decision, a single key, duplicate or empty keys', () => {
    expect(normalizeDemoGroups([
      { keys: ['a', 'b'], decision: 'maybe' },
      { keys: ['a'], decision: 'grouped' },
      { keys: ['a', 'a'], decision: 'grouped' },
      { keys: ['a', ''], decision: 'grouped' },
      { keys: ['a', 3], decision: 'grouped' },
      { decision: 'grouped' },
      null,
    ])).toEqual([]);
  });

  it('keeps one decision per part: a later overlapping entry replaces an earlier one', () => {
    expect(normalizeDemoGroups([
      { keys: ['a', 'b'], decision: 'grouped' },
      { keys: ['b', 'c'], decision: 'never' },
    ])).toEqual([{ keys: ['b', 'c'], paths: [], decision: 'never' }]);
  });
});

describe('withDecision', () => {
  it('replaces the decision for the same set', () => {
    let d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    d = withDecision(d, grouped(2, 1), DECISION.NEVER);
    expect(d).toEqual([{ ...grouped(2, 1), decision: DECISION.NEVER }]);
  });

  it('a half that grew replaces its smaller group instead of adding a second one (#1646 review)', () => {
    let d = withDecision([], grouped(1, 3), DECISION.GROUPED);
    d = withDecision(d, grouped(1, 2, 3), DECISION.GROUPED);
    expect(d).toEqual([{ ...grouped(1, 2, 3), decision: DECISION.GROUPED }]);
    const demos = [demo(1), demo(2), demo(3)];
    expect(demos.map((x) => groupOf(d, x, demos)?.part)).toEqual([1, 2, 3]);
  });

  it('keeps a decision about other demos', () => {
    let d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    d = withDecision(d, grouped(3, 4), DECISION.NEVER);
    expect(d).toHaveLength(2);
  });
});

describe('splitSets', () => {
  it('maps each split half to its queued demos, in the backend order', () => {
    const demos = [demo(2), demo(1), demo(3)];
    const [set] = splitSets([half(1, 2, 3)], demos);
    expect(set.demos.map((d) => d.name)).toEqual(['p1.dem', 'p2.dem', 'p3.dem']);
    expect(set.keys).toEqual([key(1), key(2), key(3)]);
    expect(set.paths).toEqual(['C:/demos/p1.dem', 'C:/demos/p2.dem', 'C:/demos/p3.dem']);
  });

  it('leaves out a half with a part not in the queue', () => {
    expect(splitSets([half(1, 2, 3)], [demo(1), demo(2)])).toEqual([]);
  });

  it('leaves out a half with a missing part', () => {
    expect(splitSets([half(1, 2)], [demo(1), demo(2, { missing: true })])).toEqual([]);
  });

  it('leaves out a half with a part never scanned (no file key)', () => {
    expect(splitSets([half(1, 2)], [demo(1), demo(2, { file_key: undefined })])).toEqual([]);
  });

  it('leaves out a half whose parts are copies of one file', () => {
    expect(splitSets([half(1, 2)], [demo(1), demo(2, { file_key: key(1) })])).toEqual([]);
  });

  it('reads no grouping as nothing found', () => {
    expect(splitSets(undefined, [demo(1)])).toEqual([]);
  });
});

describe('setsToOffer', () => {
  const demos = [demo(1), demo(2), demo(3), demo(4)];
  const sets = splitSets([half(1, 2), half(3, 4)], demos);

  it('offers every set nothing was decided for', () => {
    expect(setsToOffer(sets, [], new Set())).toHaveLength(2);
  });

  it('never asks again about a set grouped or refused in the project', () => {
    expect(setsToOffer(sets, withDecision([], grouped(1, 2), DECISION.GROUPED), new Set())).toEqual([sets[1]]);
    expect(setsToOffer(sets, withDecision([], grouped(4, 3), DECISION.NEVER), new Set())).toEqual([sets[0]]);
  });

  it('does not ask again in this window about a set put off', () => {
    expect(setsToOffer(sets, [], new Set([setId(sets[0].keys)]))).toEqual([sets[1]]);
  });

  it('asks again when a grouped half grew a part', () => {
    const grown = splitSets([half(1, 2, 3)], demos);
    expect(setsToOffer(grown, withDecision([], grouped(1, 3), DECISION.GROUPED), new Set())).toEqual(grown);
  });

  it('does not ask about part of a grouped half whose other part left the queue', () => {
    const smaller = splitSets([half(1, 2)], demos);
    expect(setsToOffer(smaller, withDecision([], grouped(1, 2, 3), DECISION.GROUPED), new Set())).toEqual([]);
  });
});

describe('isSetWhole', () => {
  it('is false once a part has left the queue or gone missing', () => {
    const demos = [demo(1), demo(2)];
    const [set] = splitSets([half(1, 2)], demos);
    expect(isSetWhole(set, demos)).toBe(true);
    expect(isSetWhole(set, [demos[0]])).toBe(false);
    demos[1].missing = true;
    expect(isSetWhole(set, demos)).toBe(false);
  });
});

describe('reconcile', () => {
  it('follows a renamed part by its key', () => {
    const d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    const demos = [demo(1), demo(2, { path: 'D:/moved/two.dem' })];
    const { decisions, changed } = reconcile(d, demos);
    expect(changed).toBe(true);
    expect(decisions[0].paths).toEqual(['C:/demos/p1.dem', 'D:/moved/two.dem']);
    expect(groupOf(decisions, demos[1], demos)?.part).toBe(2);
  });

  it('follows a part rewritten in place (a protocol-47 conversion or repair) by its path', () => {
    const d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    const demos = [demo(1), demo(2, { file_key: '9999-new' })];
    const { decisions, changed } = reconcile(d, demos);
    expect(changed).toBe(true);
    expect(decisions[0].keys).toEqual([key(1), '9999-new']);
    expect(groupOf(decisions, demos[1], demos)?.part).toBe(2);
  });

  it('changes nothing when the queue matches', () => {
    const d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    expect(reconcile(d, [demo(1), demo(2)]).changed).toBe(false);
  });

  it('fills the paths of a decision saved without them', () => {
    const { decisions } = reconcile([{ keys: [key(1), key(2)], paths: [], decision: 'grouped' }], [demo(1), demo(2)]);
    expect(decisions[0].paths).toEqual(['C:/demos/p1.dem', 'C:/demos/p2.dem']);
  });
});

describe('decisionsToSave', () => {
  it('drops a decision none of whose parts is in the queue', () => {
    const d = withDecision(withDecision([], grouped(1, 2), DECISION.GROUPED), grouped(3, 4), DECISION.NEVER);
    expect(decisionsToSave(d, [demo(1)])).toEqual([d[0]]);
  });
});

describe('groupOf and foundSetOf', () => {
  it('says which part of a grouped set a demo is', () => {
    const d = withDecision([], grouped(1, 2, 3), DECISION.GROUPED);
    const demos = [demo(1), demo(2), demo(3)];
    expect(groupOf(d, demos[2], demos)).toEqual({ keys: [key(1), key(2), key(3)], part: 3, count: 3 });
  });

  it('a set refused with Never is no group', () => {
    const d = withDecision([], grouped(1, 2), DECISION.NEVER);
    expect(groupOf(d, demo(1), [demo(1)])).toBeNull();
  });

  it('a demo without a file key is in no group', () => {
    const d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    expect(groupOf(d, { path: 'x.dem' }, [])).toBeNull();
  });

  it('a copy of a grouped part is not badged as a second part (#1646 review)', () => {
    const d = withDecision([], grouped(1, 2), DECISION.GROUPED);
    const copy = demo(1, { path: 'D:/backup/p1.dem', name: 'p1 copy.dem' });
    const demos = [copy, demo(1), demo(2)];
    expect(groupOf(d, demos[1], demos)?.part).toBe(1);
    expect(groupOf(d, copy, demos)).toBeNull();
  });

  it('finds the found set holding a demo', () => {
    const demos = [demo(1), demo(2), demo(3)];
    const sets = splitSets([half(1, 2)], demos);
    expect(foundSetOf(sets, demos[1])).toBe(sets[0]);
    expect(foundSetOf(sets, demos[2])).toBeNull();
  });
});
