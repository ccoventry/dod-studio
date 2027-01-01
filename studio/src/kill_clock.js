// kill_clock.js
// When two kills are the same one: how far their times and ticks may differ,
// and whether a demo's kill times say anything at all. For matching copies of
// a recording (same_highlight.js) and work set aside (set_aside.js). Pure.

/** Seconds two kill times may differ by and still be the same kill. Every
 *  real piece/copy pair agrees to 0.0000 s. A lone kill of two different
 *  recordings can look alike closer than this (0.0056 s in a project of 444
 *  demos, 176 of them HLTV), which is why one is never enough to call two
 *  demos one recording (same_highlight.js's MIN_SHARED_KILLS and
 *  isShortCutOf). For work on a demo's row, or set aside with it, one is: the
 *  other file was at its path or is a copy of it (set_aside.js). studio/scripts/copy_survey.mjs
 *  measures both. */
export const KILL_TIME_TOLERANCE_SECONDS = 0.02;

/** Frames a kill in a short cut may be off the full demo's: cutting a file
 *  off can drop or add one at its start (2 of 12 test cuts were 1 off). */
export const CUT_FRAME_TOLERANCE = 2;

/** Share of a demo's kill ticks that may carry a time another tick also
 *  carries (within KILL_TIME_TOLERANCE_SECONDS: matching can't tell them
 *  apart either) before the demo counts as having no clock. A real clock
 *  gives every tick its own time. */
const SHARED_TIME_SHARE = 0.5;

/**
 * False when `demo`'s kill clock doesn't tick: half or more of its kills at
 * different ticks carry a time another of them carries too, to within the
 * matching tolerance (a damaged or re-saved demo, #920; one whose few
 * values differ by a hair is as stuck as one with a single value, #1590).
 * Kills at one tick (a grenade's two) count once. True for a demo with
 * fewer than two kill ticks, which has nothing to contradict it. A demo of
 * four or fewer kill ticks with one such pair counts as stuck, on purpose:
 * it is then matched on the server's clock (hasServerClock), or reviewed twice. Over 158 real demos
 * (7 recorders, 10,763 kill ticks) no pair of ticks sat that close.
 */
export function hasKillClock(demo) {
  return ticks(demo, (streak, k) => streak.kills[k]?.[1]);
}

/**
 * Whether `demo`'s kills carry the server's clock (`viewdemo_times`, the demo
 * player's bar) and it ticks, by hasKillClock's rule. A demo rebuilt from
 * network traffic has one time on every frame, and this clock still, since it
 * is in the server's own messages (#920). False when a kill has no such time.
 */
export function hasServerClock(demo) {
  return (demo?.streaks || []).every((s) => (s.kills || []).every((_, k) => Number.isFinite(s.viewdemo_times?.[k])))
    && ticks(demo, (streak, k) => streak.viewdemo_times[k]);
}

/** Whether the kills' times, `secondsOf(streak, k)`, are a clock's (hasKillClock). */
function ticks(demo, secondsOf) {
  const timeOfTick = new Map();
  (demo?.streaks || []).forEach((s) => (s.kills || []).forEach((kill, k) => {
    timeOfTick.set(kill?.[0], Number(secondsOf(s, k)));
  }));
  if (timeOfTick.size < 2) return true;
  const times = [...timeOfTick.values()].sort((a, b) => a - b);
  const near = (a, b) => b - a <= KILL_TIME_TOLERANCE_SECONDS;
  let shared = 0;
  times.forEach((time, i) => {
    if ((i > 0 && near(times[i - 1], time)) || (i < times.length - 1 && near(time, times[i + 1]))) shared += 1;
  });
  return shared < times.length * SHARED_TIME_SHARE;
}
