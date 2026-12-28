import { describe, expect, it } from 'vitest';
import { carryPick, isOneAlone, isPicked, withOnly } from './capture_pick.js';
import { computeRequiredCaptureBytes } from './capture_estimate.js';
import { picksLostByRepair } from './cut_off_demos.js';
import { applyCarriedWork } from './split_carry.js';

const streak = (at, selected) => ({
  selected, start_index: 0, end_index: 0, kills: [[at * 100, at, 'BAR']], viewdemo_times: [at], player_index: 1,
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

  it('follows the clip to the repaired copy of its demo, and is missed when the copy lacks it', async () => {
    const before = demo('a.dem', streak(10, false));
    const after = demo('a_repaired.dem', streak(10, false));
    const repaired = new Map([['a.dem', after]]);
    await withOnly(before.streaks[0], async () => {
      expect(picksLostByRepair([before], [after], repaired)).toEqual([{ name: 'a.dem', missing: false, count: 1 }]);
      applyCarriedWork(before, [{ from: before.streaks[0], to: after.streaks[0], piece: after, start_index: 0, end_index: 0 }]);
      expect(isPicked(after.streaks[0])).toBe(true);
      expect(picksLostByRepair([before], [after], repaired)).toEqual([]);
    });
    carryPick(before.streaks[0], after.streaks[0]);
    expect(isPicked(after.streaks[0])).toBe(false);
  });
});
