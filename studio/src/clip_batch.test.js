import { describe, it, expect } from 'vitest';
import { createClipBatch, SPOT } from './clip_batch.js';

const PLAN = {
  can_stop_after_clip: true,
  clips: [{ demo: 1, uids: ['a'] }, { demo: 1, uids: ['b', 'c'] }, { demo: 2, uids: ['d'] }, { demo: 3, uids: ['e'] }],
};
const capturing = (index) => ({ running: true, stage: 'capturing', index, total: 4 });

function started(plan = PLAN, options) {
  let time = 1000;
  const batch = createClipBatch({ now: () => time });
  batch.status({ running: true, stage: 'preparing', index: 1, total: 3 }, options);
  batch.planned(plan);
  return { batch, later: (ms) => { time += ms; }, kinds: () => ['a', 'b', 'c', 'd', 'e'].map((uid) => batch.spotOf(uid)?.kind ?? null) };
}

describe('a running batch, clip by clip', () => {
  it('knows no clip while nothing runs', () => {
    const batch = createClipBatch();
    batch.planned(PLAN);
    batch.recorded();
    batch.goTo({ demo_index: 1, clip_index: 1 });
    expect(batch.run()).toBe(null);
    expect(batch.spotOf('a')).toBe(null);
    expect(batch.canStopAfter()).toBe(false);
  });

  it('says which clip records, which is next and the place of the rest', () => {
    const { batch, kinds } = started();
    expect(kinds()).toEqual([SPOT.NEXT, SPOT.WAITING, SPOT.WAITING, SPOT.WAITING, SPOT.WAITING]);
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    expect(kinds()).toEqual([SPOT.NOW, SPOT.NEXT, SPOT.NEXT, SPOT.WAITING, SPOT.WAITING]);
    expect(batch.spotOf('d')).toEqual({ kind: SPOT.WAITING, place: 3, total: 4 });
    batch.recorded();
    expect(kinds().slice(0, 2)).toEqual([SPOT.RECORDED, SPOT.NEXT]);
    batch.goTo({ demo_index: 2, clip_index: 1 });
    // The second clip's end was not heard of, but the game went on.
    expect(kinds()).toEqual([SPOT.RECORDED, SPOT.RECORDED, SPOT.RECORDED, SPOT.NOW, SPOT.NEXT]);
    expect(batch.position()).toEqual({ n: 3, total: 4, uids: ['d'] });
    expect(batch.spotOf('not in it')).toBe(null);
  });

  it('counts by the reports while no plan came', () => {
    const { batch } = started({});
    batch.status(capturing(2));
    expect(batch.position()).toEqual({ n: 3, total: 4, uids: [] });
    expect(batch.canStopAfter()).toBe(false);
  });

  it('a demo the game skipped takes its clips along, but not one it recorded', () => {
    const { batch, kinds } = started();
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    batch.recorded();
    batch.skipped({ number: 1, why: 'it stopped' });
    expect(kinds()).toEqual([SPOT.RECORDED, SPOT.SKIPPED, SPOT.SKIPPED, SPOT.NEXT, SPOT.WAITING]);
    expect(batch.spotOf('b').why).toBe('it stopped');
    batch.goTo({ demo_index: 2, clip_index: 1 });
    expect(batch.spotOf('b').kind).toBe(SPOT.SKIPPED);
  });

  it('can stop after a clip only while there are more to come', () => {
    const { batch, kinds } = started();
    expect(batch.canStopAfter()).toBe(false);
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    expect(batch.canStopAfter()).toBe(true);
    batch.stopping(true);
    // Nothing promises the rest a turn now.
    expect(kinds()).toEqual([SPOT.NOW, null, null, null, null]);
    batch.stopping(false);
    batch.goTo({ demo_index: 3, clip_index: 1 });
    expect(batch.canStopAfter()).toBe(false);
  });

  it('is not offered to a batch that runs from patched demos', () => {
    const { batch } = started({ ...PLAN, can_stop_after_clip: false });
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    expect(batch.canStopAfter()).toBe(false);
  });

  it('says no place once its takes are checked, and how long it ran at its end', () => {
    const { batch, later, kinds } = started();
    batch.status({ ...capturing(0), seconds_left: 90 });
    batch.goTo({ demo_index: 1, clip_index: 1 });
    batch.room('held');
    later(5000);
    expect(batch.run()).toMatchObject({ room: 'held', left: { seconds: 90, at: 1000 } });
    batch.status({ running: true, stage: 'checking', index: 1, total: 4 });
    expect(kinds()).toEqual([null, null, null, null, null]);
    expect(batch.run()).toMatchObject({ room: null, left: null });
    expect(batch.status({ running: false }).ms).toBe(5000);
    expect(batch.run()).toBe(null);
    expect(batch.status({ running: false })).toBe(null);
  });

  it("a test's batch is no clip's", () => {
    const { batch, kinds } = started(PLAN, { test: true });
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    expect(kinds()).toEqual([null, null, null, null, null]);
    expect(batch.canStopAfter()).toBe(false);
  });
});
