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
    batch.started({ clip: 0 });
    batch.recorded({ clip: 0 });
    batch.goTo({ demo_index: 1, clip_index: 1 });
    expect(batch.run()).toBe(null);
    expect(batch.spotOf('a')).toBe(null);
    expect(batch.canStopAfter()).toBe(false);
  });

  it('says which clip is next, which records, and the place of the rest', () => {
    const { batch, kinds } = started();
    expect(kinds()).toEqual([SPOT.NEXT, SPOT.WAITING, SPOT.WAITING, SPOT.WAITING, SPOT.WAITING]);
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    // On its way there, nothing records yet.
    expect(kinds()).toEqual([SPOT.NEXT, SPOT.WAITING, SPOT.WAITING, SPOT.WAITING, SPOT.WAITING]);
    expect(batch.position().n).toBe(1);
    batch.started({ clip: 0 });
    expect(kinds()).toEqual([SPOT.NOW, SPOT.NEXT, SPOT.NEXT, SPOT.WAITING, SPOT.WAITING]);
    expect(batch.spotOf('d')).toEqual({ kind: SPOT.WAITING, place: 3, total: 4 });
    batch.recorded({ clip: 0 });
    expect(kinds().slice(0, 2)).toEqual([SPOT.RECORDED, SPOT.NEXT]);
    batch.goTo({ demo_index: 2, clip_index: 1 });
    batch.started({ clip: 2 });
    // The second clip's end was not heard of, but the game went on.
    expect(kinds()).toEqual([SPOT.RECORDED, SPOT.RECORDED, SPOT.RECORDED, SPOT.NOW, SPOT.NEXT]);
    expect(batch.position()).toEqual({ n: 3, total: 4, uids: ['d'] });
    expect(batch.spotOf('not in it')).toBe(null);
  });

  it('follows two clips the game records without going to the second', () => {
    const { batch, kinds } = started();
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    batch.started({ clip: 0 });
    batch.recorded({ clip: 0 });
    batch.started({ clip: 1 });
    expect(kinds()).toEqual([SPOT.RECORDED, SPOT.NOW, SPOT.NOW, SPOT.NEXT, SPOT.WAITING]);
    expect(batch.position().n).toBe(2);
    batch.recorded({ clip: 1 });
    batch.started({ clip: 2 });
    batch.recorded({ clip: 2 });
    batch.started({ clip: 3 });
    expect(batch.canStopAfter()).toBe(false);
  });

  it('takes the clip the game went to when a marker names none', () => {
    const { batch, kinds } = started();
    batch.status(capturing(1));
    batch.goTo({ demo_index: 1, clip_index: 2 });
    batch.started({ clip: null });
    expect(kinds()[1]).toBe(SPOT.NOW);
    batch.recorded({ clip: null });
    expect(kinds()[1]).toBe(SPOT.RECORDED);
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
    batch.started({ clip: 0 });
    batch.recorded({ clip: 0 });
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
    // Nothing promises the rest a turn now, and the clip it goes to still gets its own.
    expect(kinds()).toEqual([SPOT.NEXT, null, null, null, null]);
    batch.started({ clip: 0 });
    expect(kinds()).toEqual([SPOT.NOW, null, null, null, null]);
    // It stops here, whatever the game says it would go to.
    batch.recorded({ clip: 0 });
    batch.goTo({ demo_index: 1, clip_index: 2 });
    expect(kinds()).toEqual([SPOT.RECORDED, null, null, null, null]);
    expect(batch.position().n).toBe(1);
    batch.stopping(false);
    batch.goTo({ demo_index: 3, clip_index: 1 });
    expect(batch.canStopAfter()).toBe(false);
  });

  it('while the batch holds for room, it stops without the clip it would go to', () => {
    const { batch, kinds } = started();
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    batch.started({ clip: 0 });
    batch.recorded({ clip: 0 });
    expect(batch.isHeld()).toBe(false);
    expect(batch.position().n).toBe(1);
    batch.held({ held: true });
    // Before the game named the next clip, and after.
    expect(batch.position()).toMatchObject({ n: 2, uids: ['b', 'c'] });
    batch.goTo({ demo_index: 1, clip_index: 2 });
    expect(batch.position().n).toBe(2);
    batch.stopping(true, true);
    expect(kinds()).toEqual([SPOT.RECORDED, null, null, null, null]);
    // It went on after all: that clip is recorded, and is the last.
    batch.started({ clip: 1 });
    expect(batch.run().stopsHere).toBe(false);
    expect(kinds()).toEqual([SPOT.RECORDED, SPOT.NOW, SPOT.NOW, null, null]);
  });

  it('can stop while it holds before the last clip, which is one to leave out', () => {
    const { batch } = started();
    batch.status(capturing(3));
    batch.goTo({ demo_index: 3, clip_index: 1 });
    expect(batch.canStopAfter()).toBe(false);
    batch.held({ held: true });
    expect(batch.canStopAfter()).toBe(true);
    batch.held({ held: false });
    expect(batch.canStopAfter()).toBe(false);
  });

  it('ends where it holds once the clip it was to stop after is done, and not before', () => {
    const { batch, kinds } = started();
    batch.status(capturing(0));
    batch.goTo({ demo_index: 1, clip_index: 1 });
    batch.started({ clip: 0 });
    batch.recorded({ clip: 0 });
    batch.goTo({ demo_index: 1, clip_index: 2 });
    // Asked for on the way to the second clip, which the hold then comes before.
    batch.stopping(true);
    batch.held({ held: true });
    expect(batch.run().stopsHere).toBe(false);
    expect(kinds()[1]).toBe(SPOT.NEXT);
    batch.started({ clip: 1 });
    batch.recorded({ clip: 1 });
    batch.held({ held: true });
    expect(batch.run().stopsHere).toBe(true);
    expect(kinds()).toEqual([SPOT.RECORDED, SPOT.RECORDED, SPOT.RECORDED, null, null]);
    // It ended as it held: the game never says that it goes on.
    batch.status({ running: true, stage: 'checking', index: 2, total: 4 });
    expect(batch.isHeld()).toBe(false);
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
