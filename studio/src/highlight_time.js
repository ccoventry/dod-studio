// highlight_time.js
// The Time and Dur. columns on Highlight Details.
//
// start_tick/end_tick are frame-record indices, not seconds x tickrate.
// Records are not evenly spaced (more around map changes and loading), so
// dividing by the tickrate drifts further from the demo player's clock the
// later the highlight is (#464). The streak already carries real times:
//  - viewdemo_times[i]: kill i on the demo player's (VCR bar) clock
//  - kills[i][1]: kill i's absolute time in seconds
// Both follow the selected Kill Range, as start_tick/end_tick did.

/** Seconds two kill times may differ by and still be the same kill. Every
 *  real piece/copy pair agrees to 0.0000 s. A lone kill of two different
 *  recordings can look alike closer than this (0.0056 s in a project of 444
 *  demos, 176 of them HLTV), which is why one is never enough: see
 *  same_highlight.js's MIN_SHARED_KILLS and isShortCutOf. studio/scripts/copy_survey.mjs
 *  measures both. */
export const KILL_TIME_TOLERANCE_SECONDS = 0.02;

/** Frames a kill in a short cut may be off the full demo's: cutting a file
 *  off can drop or add one at its start (2 of 12 test cuts were 1 off). */
export const CUT_FRAME_TOLERANCE = 2;

function selectedRange(streak) {
  const kills = streak.kills || [];
  const last = Math.max(kills.length - 1, 0);
  const end = Math.min(streak.end_index ?? last, last);
  const start = Math.min(streak.start_index ?? 0, end);
  return { start, end };
}

/**
 * Seconds on the demo player's clock at the first selected kill.
 * Falls back to start_tick / tickrate only for projects saved before
 * viewdemo_times existed.
 */
export function highlightStartSeconds(streak, tickrate) {
  const times = streak.viewdemo_times || [];
  if (times.length > 0) {
    const { start } = selectedRange(streak);
    return times[Math.min(start, times.length - 1)];
  }
  return streak.start_tick / (tickrate || 100);
}

/** Seconds from the first selected kill to the last. */
export function highlightDurationSeconds(streak, tickrate) {
  const kills = streak.kills || [];
  if (kills.length > 0) {
    const { start, end } = selectedRange(streak);
    return Math.max(kills[end][1] - kills[start][1], 0);
  }
  return (streak.end_tick - streak.start_tick) / (tickrate || 100);
}

/**
 * Seconds on the demo player's clock at the last selected kill, or null for
 * a highlight saved before viewdemo_times existed (it has no clock to compare
 * with a damage point's).
 */
export function highlightEndSeconds(streak) {
  const times = streak.viewdemo_times || [];
  if (times.length === 0) return null;
  const { end } = selectedRange(streak);
  return times[Math.min(end, times.length - 1)];
}
