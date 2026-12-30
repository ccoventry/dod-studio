import { describe, it, expect } from 'vitest';
import { hasKillClock, hasServerClock } from './kill_clock.js';

/** A demo with one highlight per list of `[seconds, tick]`; the tick follows
 *  from the seconds when it is left out. */
const demo = (...highlights) => ({
  streaks: highlights.map((kills) => ({ kills: kills.map(([secs, tick = Math.round(secs * 392)]) => [tick, secs, 'K98']) })),
});
// Seven kills as in a real project's demo (k4b00m7.dodstudio).
const TIMES = [[70.44], [85.37, 92.71, 134.73, 145.59], [166.47, 175.41]];
/** That demo with the times `timeAt(i, j)` gives, i the highlight, j the kill. */
const timed = (timeAt) => demo(...TIMES.map((secs, i) => secs.map((_, j) => [timeAt(i, j), 1000 * i + j])));

describe('whether a demo\'s kill clock runs', () => {
  it('does in a real demo, and in one with a single kill, which has nothing to contradict it', () => {
    expect(hasKillClock(demo(...TIMES.map((secs) => secs.map((s) => [s]))))).toBe(true);
    expect(hasKillClock(demo([[0.0009]]))).toBe(true);
    expect(hasKillClock({})).toBe(true);
  });

  it('is stuck when half or more of the kills share a time (#920)', () => {
    // The bad USB-stick copy: every kill at 0.000932483 s.
    expect(hasKillClock(timed(() => 0.000932483))).toBe(false);
    expect(hasKillClock(timed((i, j) => ((i + j) % 2 ? 0.001 : 0.0009)))).toBe(false);
  });

  it('counts times within the matching tolerance as one time (#1590)', () => {
    let n = 0;
    expect(hasKillClock(timed(() => 0.0009 + 0.00001 * n++))).toBe(false);
  });

  it('runs when only a few kills share a time', () => {
    const d = demo(...TIMES.map((secs) => secs.map((s) => [s])));
    d.streaks[1].kills[1][1] = d.streaks[1].kills[0][1];
    expect(hasKillClock(d)).toBe(true);
  });

  it('counts kills at one tick (a grenade\'s two) once', () => {
    expect(hasKillClock(demo([[10, 3920], [10, 3920]], [[50]]))).toBe(true);
  });

  it('runs with a quick double among five kill ticks, and counts as stuck among three, on purpose (#1590)', () => {
    const inTurn = (...secs) => demo(secs.map((s, i) => [s, 100 + i]));
    expect(hasKillClock(inTurn(100, 100.015, 130, 160, 190))).toBe(true);
    expect(hasKillClock(inTurn(100, 100.015, 100.5))).toBe(false);
  });
});

describe('whether a demo\'s kills carry the server\'s clock', () => {
  const onServer = (timeAt) => {
    const d = timed(() => 0.0009);
    d.streaks.forEach((s, i) => { s.viewdemo_times = s.kills.map((_, j) => timeAt(i, j)); });
    return d;
  };

  it('does when every kill has a time and they run, whatever the recording\'s clock says (#920)', () => {
    expect(hasServerClock(onServer((i, j) => 300 + TIMES[i][j]))).toBe(true);
  });

  it('does not when they are stuck, or a kill has none', () => {
    expect(hasServerClock(onServer(() => 300))).toBe(false);
    expect(hasServerClock(onServer((i, j) => (i + j ? 300 + TIMES[i][j] : null)))).toBe(false);
    expect(hasServerClock(timed((i, j) => TIMES[i][j]))).toBe(false);
  });
});
