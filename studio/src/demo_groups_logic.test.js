import { describe, it, expect } from 'vitest';
import {
  DECISION, decisionFor, foundSetOf, groupOf, normalizeDemoGroups, setId, setsToOffer, splitSets,
  withDecision, withoutDecision,
} from './demo_groups_logic.js';

const demo = (n, extra = {}) => ({ path: `C:/demos/p${n}.dem`, name: `p${n}.dem`, file_key: `100${n}-abc${n}`, ...extra });
const half = (...ns) => ({
  paths: ns.map((n) => `C:/demos/p${n}.dem`), map: 'dod_saints2_b2', recorder_name: 'stealth',
  server: 'K@R - Atlanta', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
});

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

  it('keeps well-formed entries', () => {
    const raw = [{ keys: ['a', 'b'], decision: 'grouped' }, { keys: ['c', 'd', 'e'], decision: 'never' }];
    expect(normalizeDemoGroups(raw)).toEqual(raw);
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

  it('keeps the last decision for one set', () => {
    expect(normalizeDemoGroups([
      { keys: ['a', 'b'], decision: 'grouped' },
      { keys: ['b', 'a'], decision: 'never' },
    ])).toEqual([{ keys: ['b', 'a'], decision: 'never' }]);
  });
});

describe('decisions', () => {
  it('sets, replaces and removes a decision by its set of keys', () => {
    let d = withDecision([], ['a', 'b'], DECISION.GROUPED);
    expect(decisionFor(d, ['b', 'a'])).toBe(DECISION.GROUPED);
    d = withDecision(d, ['b', 'a'], DECISION.NEVER);
    expect(d).toHaveLength(1);
    expect(decisionFor(d, ['a', 'b'])).toBe(DECISION.NEVER);
    expect(decisionFor(withoutDecision(d, ['a', 'b']), ['a', 'b'])).toBeNull();
  });

  it('a different set of keys is another decision', () => {
    const d = withDecision([], ['a', 'b'], DECISION.GROUPED);
    expect(decisionFor(d, ['a', 'b', 'c'])).toBeNull();
  });
});

describe('splitSets', () => {
  it('maps each split half to its queued demos, in the backend order', () => {
    const demos = [demo(2), demo(1), demo(3)];
    const [set] = splitSets([half(1, 2, 3)], demos);
    expect(set.demos.map((d) => d.name)).toEqual(['p1.dem', 'p2.dem', 'p3.dem']);
    expect(set.keys).toEqual(['1001-abc1', '1002-abc2', '1003-abc3']);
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
    expect(splitSets([half(1, 2)], [demo(1), demo(2, { file_key: '1001-abc1' })])).toEqual([]);
  });

  it('reads no grouping as nothing found', () => {
    expect(splitSets(undefined, [demo(1)])).toEqual([]);
  });
});

describe('setsToOffer', () => {
  const sets = splitSets([half(1, 2), half(3, 4)], [demo(1), demo(2), demo(3), demo(4)]);

  it('offers every set nothing was decided for', () => {
    expect(setsToOffer(sets, [], new Set())).toHaveLength(2);
  });

  it('never asks again about a set grouped or refused in the project', () => {
    const grouped = withDecision([], sets[0].keys, DECISION.GROUPED);
    expect(setsToOffer(sets, grouped, new Set())).toEqual([sets[1]]);
    const never = withDecision([], [...sets[1].keys].reverse(), DECISION.NEVER);
    expect(setsToOffer(sets, never, new Set())).toEqual([sets[0]]);
  });

  it('does not ask again in this window about a set put off', () => {
    expect(setsToOffer(sets, [], new Set([setId(sets[0].keys)]))).toEqual([sets[1]]);
  });

  it('finds a renamed demo by its file key', () => {
    const renamed = [demo(1, { path: 'D:/moved/one.dem' }), demo(2, { path: 'D:/moved/two.dem' })];
    const grouped = withDecision([], sets[0].keys, DECISION.GROUPED);
    expect(groupOf(grouped, renamed[1])).toEqual({ keys: sets[0].keys, part: 2, count: 2 });
  });
});

describe('groupOf and foundSetOf', () => {
  it('says which part of a grouped set a demo is', () => {
    const d = withDecision([], ['k1', 'k2', 'k3'], DECISION.GROUPED);
    expect(groupOf(d, { file_key: 'k3' })).toEqual({ keys: ['k1', 'k2', 'k3'], part: 3, count: 3 });
  });

  it('a set refused with Never is no group', () => {
    const d = withDecision([], ['k1', 'k2'], DECISION.NEVER);
    expect(groupOf(d, { file_key: 'k1' })).toBeNull();
  });

  it('a demo without a file key is in no group', () => {
    const d = withDecision([], ['k1', 'k2'], DECISION.GROUPED);
    expect(groupOf(d, { path: 'x.dem' })).toBeNull();
  });

  it('finds the found set holding a demo', () => {
    const sets = splitSets([half(1, 2)], [demo(1), demo(2), demo(3)]);
    expect(foundSetOf(sets, demo(2))).toBe(sets[0]);
    expect(foundSetOf(sets, demo(3))).toBeNull();
  });
});
