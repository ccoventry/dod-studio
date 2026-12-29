import { describe, it, expect, vi } from 'vitest';
import { TRY, createAfterDamageTries } from './after_damage_tries.js';

const damagedDemo = (name = 'a') => ({ path: `C:/demos/${name}.dem`, damage: { read_up_to_secs: 300.4 } });
const FOUND = { tickrate: 100, streaks: [{ kill_count: 3 }] };

/** The tries with a `look` answered by hand: `answers[i].resolve(found)` for the i-th. */
function setUp({ held = false } = {}) {
  const answers = [];
  const state = { held };
  const look = vi.fn(() => new Promise((resolve, reject) => { answers.push({ resolve, reject }); }));
  const stop = vi.fn();
  const tries = createAfterDamageTries({ look, stop, isHeld: () => state.held, firstId: 1 });
  const heard = vi.fn();
  tries.onChange(heard);
  /** Opens `demo` as Highlight Details does. */
  const open = (demo, offer = 'offered', tried = null) => {
    tries.show([demo]);
    tries.hear(demo, 'checking', null);
    tries.hear(demo, offer, tried);
  };
  return { tries, answers, look, stop, heard, open, state };
}

const settled = () => new Promise((resolve) => { setTimeout(resolve); });

describe('what a repair of a damaged demo would bring back', () => {
  it('is looked for once Repair is offered, and kept', async () => {
    const { tries, answers, look, heard, open } = setUp();
    const demo = damagedDemo();
    tries.show([demo]);
    tries.hear(demo, 'checking', null);
    expect(look).not.toHaveBeenCalled();
    tries.hear(demo, 'offered', null);
    expect(look).toHaveBeenCalledWith({ tryId: 1, path: demo.path, damageSecs: 300.4 });
    tries.progress({ try_id: 1, fraction: 0.4 });
    expect(tries.of(demo)).toEqual({ status: TRY.LOOKING, fraction: 0.4 });
    answers[0].resolve(FOUND);
    await settled();
    expect(tries.of(demo)).toEqual({ status: TRY.FOUND, ...FOUND });
    expect(heard).toHaveBeenLastCalledWith(demo);
    open(demo); // drawn again
    expect(look).toHaveBeenCalledTimes(1);
  });

  it('is not looked for where Repair is not offered, or was tried', () => {
    const { tries, look, open } = setUp();
    ['cut_off', 'cannot', 'split', 'none', 'running'].forEach((offer, i) => open(damagedDemo(`d${i}`), offer));
    const refused = damagedDemo('refused');
    open(refused, 'offered', { verdict: 'refused', reasons: [] });
    expect(look).not.toHaveBeenCalled();
    expect(tries.of(refused)).toBeNull();
  });

  it('a redraw while it looks neither stops it nor starts another', () => {
    const { look, stop, open } = setUp();
    const demo = damagedDemo();
    open(demo);
    open(demo);
    expect(look).toHaveBeenCalledTimes(1);
    expect(stop).not.toHaveBeenCalled();
  });

  it('opening another demo stops it, and coming back looks again', async () => {
    const { tries, answers, look, stop, open } = setUp();
    const [a, b] = [damagedDemo('a'), damagedDemo('b')];
    open(a);
    open(b);
    expect(stop).toHaveBeenCalledWith(1);
    open(a);
    expect(look).toHaveBeenCalledTimes(3);
    answers[0].resolve(null); // the stopped one's answer
    await settled();
    expect(tries.of(a)).toEqual({ status: TRY.LOOKING, fraction: 0 });
  });

  it("the demo's own Repair stops it, and what was found stays while that repair runs", async () => {
    const { tries, answers, stop, open } = setUp();
    const [a, b] = [damagedDemo('a'), damagedDemo('b')];
    open(a);
    tries.hear(a, 'running', null);
    expect(stop).toHaveBeenCalledWith(1);
    expect(tries.of(a)).toBeNull();
    open(b);
    answers[1].resolve(FOUND);
    await settled();
    tries.hear(b, 'running', null);
    expect(tries.of(b).status).toBe(TRY.FOUND);
    expect(tries.isRepairing(b)).toBe(true);
    tries.hear(b, 'offered', { verdict: 'failed', error: 'x' });
    expect(tries.of(b)).toBeNull();
  });

  it('waits for a batch, and gives way to one that starts', () => {
    const { tries, look, stop, open, state } = setUp({ held: true });
    const demo = damagedDemo();
    open(demo);
    expect(look).not.toHaveBeenCalled();
    state.held = false;
    tries.batchChanged(false);
    expect(look).toHaveBeenCalledTimes(1);
    state.held = true;
    tries.batchChanged(true);
    expect(stop).toHaveBeenCalledWith(1);
    expect(tries.of(demo)).toBeNull();
  });

  it('a try that finds nothing to read, or fails, is not repeated; a rescan is', async () => {
    const { tries, answers, look, open } = setUp();
    const [a, b] = [damagedDemo('a'), damagedDemo('b')];
    open(a);
    answers[0].resolve(null);
    open(b);
    answers[1].reject(new Error('gone'));
    await settled();
    open(b);
    expect(tries.of(b)).toEqual({ status: TRY.UNREADABLE });
    expect(look).toHaveBeenCalledTimes(2);
    b.damage = { read_up_to_secs: 200 };
    open(b);
    expect(look).toHaveBeenCalledTimes(3);
  });
});
