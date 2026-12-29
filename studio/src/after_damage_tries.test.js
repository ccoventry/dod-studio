import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
import { TRY, createAfterDamageTries } from './after_damage_tries.js';

const damagedDemo = (name = 'a') => ({ path: `C:/demos/${name}.dem`, damage: { read_up_to_secs: 300.4 } });
const FOUND = { tickrate: 100, streaks: [{ kill_count: 3 }] };

/** The tries with a `look` answered by hand: `answers[i].resolve(found)` for the i-th. */
function setUp({ busy = false } = {}) {
  const answers = [];
  const state = { busy };
  const look = vi.fn(() => new Promise((resolve, reject) => { answers.push({ resolve, reject }); }));
  const stop = vi.fn();
  const tries = createAfterDamageTries({ look, stop, isBusy: () => state.busy, firstId: 1 });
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

/** Lets answers land and, for `ms`, the timer run. */
const wait = (ms = 0) => vi.advanceTimersByTimeAsync(ms);

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

describe('what a repair of a damaged demo would bring back', () => {
  it('is looked for once Repair is offered, and kept', async () => {
    const { tries, answers, look, heard, open } = setUp();
    const demo = damagedDemo();
    expect(tries.of(demo)).toBeNull();
    tries.show([demo]);
    tries.hear(demo, 'checking', null);
    expect(look).not.toHaveBeenCalled();
    tries.hear(demo, 'offered', null);
    expect(look).toHaveBeenCalledWith({ tryId: 1, path: demo.path, damageSecs: 300.4 });
    tries.progress({ try_id: 1, fraction: 0.4 });
    expect(tries.of(demo)).toEqual({ status: TRY.LOOKING, fraction: 0.4 });
    answers[0].resolve(FOUND);
    await wait();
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
    await wait();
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
    await wait();
    tries.hear(b, 'running', null);
    expect(tries.of(b).status).toBe(TRY.FOUND);
    expect(tries.isRepairing(b)).toBe(true);
    tries.hear(b, 'offered', { verdict: 'failed', error: 'x' });
    expect(tries.of(b)).toBeNull();
  });

  it('a repair run elsewhere, which ends with Repair offered as before, takes away what was found and says so', async () => {
    const { tries, answers, heard, open } = setUp();
    const demo = damagedDemo();
    open(demo);
    answers[0].resolve(FOUND);
    await wait();
    heard.mockClear();
    tries.hear(demo, 'offered', null); // asked again, nothing new
    expect(heard).not.toHaveBeenCalled();
    tries.hear(demo, 'offered', { verdict: 'refused', reasons: [] });
    expect(tries.of(demo)).toBeNull();
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it('waits for a batch or a scan', async () => {
    const { tries, look, open, state } = setUp({ busy: true });
    const demo = damagedDemo();
    open(demo);
    await wait(5000);
    expect(look).not.toHaveBeenCalled();
    state.busy = false; // a start that is called off tells nobody
    await wait(1000);
    expect(look).toHaveBeenCalledTimes(1);
    expect(tries.of(demo).status).toBe(TRY.LOOKING);
  });

  it('gives way to a batch or a scan that starts, and goes on after it', async () => {
    const { tries, look, stop, heard, open, state } = setUp();
    const demo = damagedDemo();
    open(demo);
    state.busy = true;
    heard.mockClear();
    await wait(1000);
    expect(stop.mock.calls).toEqual([[1]]);
    expect(tries.of(demo)).toBeNull();
    expect(heard).toHaveBeenCalledWith(demo);
    state.busy = false;
    await wait(1000);
    expect(look).toHaveBeenCalledTimes(2);
  });

  it('asks nothing more once it is settled, or another demo is opened', async () => {
    const { tries, answers, open } = setUp();
    open(damagedDemo('a'));
    answers[0].resolve(FOUND);
    await wait();
    expect(vi.getTimerCount()).toBe(0);
    open(damagedDemo('b'));
    expect(vi.getTimerCount()).toBe(1);
    tries.show([{ path: 'C:/demos/whole.dem', damage: null }]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("is not started by a word on a demo's Repair that comes after another was opened", async () => {
    const { tries, look, open } = setUp();
    const [a, b, c] = ['a', 'b', 'c'].map(damagedDemo);
    tries.show([a]);
    tries.hear(a, 'checking', null);
    open(b);
    tries.hear(a, 'offered', null); // the first answer
    open(c);
    tries.hear(b, 'offered', null); // a second look at one that was offered
    await wait(1000);
    expect(look.mock.calls.map(([{ path }]) => path)).toEqual([b.path, c.path]);
  });

  it('is not looked for after damage in a later map: the first map, which is listed, is whole', () => {
    const { tries, look, open } = setUp();
    const demo = { ...damagedDemo(), signon_maps: ['dod_anzio', 'dod_kalt'] };
    open(demo);
    expect(look).not.toHaveBeenCalled();
    expect(tries.of(demo)).toBeNull();
  });

  it('a try that finds nothing to read is not repeated; a rescan is', async () => {
    const { tries, answers, look, open } = setUp();
    const [a, b] = [damagedDemo('a'), damagedDemo('b')];
    open(a);
    answers[0].resolve(null);
    await wait();
    open(b);
    open(a);
    expect(tries.of(a)).toEqual({ status: TRY.UNREADABLE });
    expect(look).toHaveBeenCalledTimes(2);
    a.damage = { read_up_to_secs: 200 };
    open(a);
    expect(look).toHaveBeenCalledTimes(3);
  });

  it("a file that couldn't be read is tried again when it is opened again or found elsewhere, not on a redraw", async () => {
    const { answers, look, open } = setUp();
    const demo = damagedDemo();
    open(demo);
    answers[0].reject(new Error('gone'));
    await wait(1000);
    open(demo);
    expect(look).toHaveBeenCalledTimes(1);
    demo.path = 'D:/demos/a.dem'; // Locate…
    open(demo);
    expect(look).toHaveBeenCalledTimes(2);
    answers[1].reject(new Error('locked'));
    await wait();
    open(damagedDemo('b'));
    open(demo);
    expect(look).toHaveBeenLastCalledWith({ tryId: 4, path: demo.path, damageSecs: 300.4 });
  });
});
