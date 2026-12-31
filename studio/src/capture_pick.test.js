import { describe, expect, it } from 'vitest';
import { carryPick, isNarrowed, isOneAlone, isPicked, withJust, withOnly } from './capture_pick.js';
import { computeRequiredCaptureBytes } from './capture_estimate.js';
import { picksLostByRepair } from './cut_off_demos.js';
import { applyMatchedWork } from './set_aside_work.js';
import { matchSplitHighlights } from './split_carry.js';

const streak = (at, selected, weapon = 'BAR') => ({
  selected, start_index: 0, end_index: 0, kills: [[at * 100, at, weapon]], viewdemo_times: [at], player_index: 1,
});
const demo = (path, ...streaks) => ({ path, streaks });

describe('what a batch takes', () => {
  it('is what is ticked', () => {
    expect([streak(1, true), streak(2, false), {}].map(isPicked)).toEqual([true, false, false]);
    expect(isOneAlone()).toBe(false);
  });

  it('is one highlight alone while that is captured, whatever is ticked, and no tick changes', async () => {
    const [ticked, one] = [streak(1, true), streak(2, false)];
    const during = await withOnly(one, async () => [isPicked(ticked), isPicked(one), isOneAlone()]);
    expect(during).toEqual([false, true, true]);
    expect([ticked.selected, one.selected]).toEqual([true, false]);
    expect([isPicked(ticked), isPicked(one), isOneAlone()]).toEqual([true, false, false]);
  });

  it('is just the clips asked for, as if they were what is ticked', async () => {
    const [ticked, one, other] = [streak(1, true), streak(2, false), streak(3, true)];
    const during = await withJust([one, other], async () => [isPicked(ticked), isPicked(one), isPicked(other), isOneAlone(), isNarrowed()]);
    expect(during).toEqual([false, true, true, false, true]);
    expect([isPicked(ticked), isPicked(one), isNarrowed()]).toEqual([true, false, false]);
  });

  it('is what is ticked again after a check that threw', async () => {
    const ticked = streak(1, true);
    await expect(withOnly(streak(2, false), async () => { throw new Error('no'); })).rejects.toThrow('no');
    expect(isPicked(ticked)).toBe(true);
  });

  it('is sized by the one clip', async () => {
    const opts = { preRollSeconds: 0, postRollSeconds: 0, recordStartLead: 1, recordStopTrail: 1, captureFps: 10, resWidth: 10, resHeight: 10 };
    const [a, b, c] = [streak(10, true), streak(100, true), streak(200, false)];
    const demos = [demo('a.dem', a, b, c)];
    const all = computeRequiredCaptureBytes(demos, opts);
    const one = await withOnly(c, async () => computeRequiredCaptureBytes(demos, opts));
    expect(one).toBeGreaterThan(0);
    expect(all).toBe(2 * one);
  });

  it('follows a clip with no work on it to the repaired copy of its demo', async () => {
    const [before, after] = ['a.dem', 'a_repaired.dem'].map((path) => demo(path, streak(10, false), streak(50, false, 'K98')));
    const repaired = new Map([['a.dem', after]]);
    await withOnly(before.streaks[0], async () => {
      const result = matchSplitHighlights(before, [{ ...after, splitIndex: 0 }]);
      // It had no work, so nothing says that its work was kept.
      expect([result.carried, result.uncarried, result.setAside, result.withWork]).toEqual([[], [], [], 0]);
      applyMatchedWork(before, result);
      expect(after.streaks.map(isPicked)).toEqual([true, false]);
      expect(picksLostByRepair([before], [after], repaired)).toEqual([]);
    });
    carryPick(before.streaks[0], after.streaks[0]);
    expect(isPicked(after.streaks[0])).toBe(false);
  });

  it('is missed when the repaired copy lacks it', async () => {
    const [before, after] = [demo('a.dem', streak(10, false)), demo('a_repaired.dem')];
    await withOnly(before.streaks[0], async () => {
      expect(picksLostByRepair([before], [after], new Map([['a.dem', after]]))).toEqual([{ name: 'a.dem', missing: false, count: 1 }]);
    });
  });
});
