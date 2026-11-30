// queue_same_highlights.js
// The queue's repeat highlights (#1584): which highlights another copy of
// their recording in the queue also has (same_highlight.js decides), for
// Highlight Details' "Same as" note, Select All and Review to skip.
//
// Worked out when asked and kept until the queue's demos change (a scan,
// a rescan, a removal or a project load replace demo objects or their
// highlight lists), never stored in the project: the copies can come and
// go between sessions, and a stale answer would hide a highlight whose
// other copy is gone.

import { findSameHighlights, applyRepeatWork } from './same_highlight.js';
import { streakUid } from './take_index.js';
import { updateStreakVisuals } from './streak_visuals.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

const NONE = Object.freeze({ repeats: new Map(), demos: 0, ms: 0 });

/** What the queue holds right now, by identity: the demos and each one's
 *  highlight list. A scan or rescan replaces one or the other. */
function shapeOf(demos) {
  return demos.flatMap((d) => [d, d.streaks]);
}

function sameShape(a, b) {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

/**
 * @param {object} deps
 *   getDemos() the queue;
 *   onCarried() after work was carried onto kept highlights (their ticks,
 *   count and timeline already follow a carried Kill Range): mark the
 *   project dirty and redraw;
 *   log(line) the activity log (tests pass their own);
 *   now() the clock in ms.
 * @returns {{ current, repeatOf, reviewSkipKeys, applyNewRepeats }}
 */
export function createQueueSameHighlights({
  getDemos, onCarried = () => {}, log = logFrontendEvent, now = () => Date.now(),
}) {
  let shape = [];
  let result = NONE;
  // Repeats whose work was offered to their kept highlight already this
  // session: a mark cleared on the kept one later isn't put back.
  const carried = new WeakSet();

  // The result the activity log last heard about, so each change is logged once.
  let logged = NONE;

  /** The repeats in the queue as it is now (findSameHighlights' result),
   *  worked out again only when the queue's demos changed. */
  function current() {
    const demos = getDemos() || [];
    const shapeNow = shapeOf(demos);
    if (sameShape(shapeNow, shape)) return result;
    const startedAt = now();
    shape = shapeNow;
    result = demos.length ? { ...findSameHighlights(demos), ms: now() - startedAt } : NONE;
    return result;
  }

  /** The repeat entry for `streak`, or null when it is no repeat. */
  function repeatOf(streak) {
    return current().repeats.get(streak) || null;
  }

  /** The Review keys (streakUid) of the repeats a review skips: every one
   *  not ticked for capture. One ticked by hand is reviewed on purpose. */
  function reviewSkipKeys() {
    const keys = new Set();
    current().repeats.forEach((r, streak) => {
      if (streak.selected !== true) keys.add(streakUid(r.demo.path, streak));
    });
    return keys;
  }

  /**
   * Logs what changed since the last call (how many repeats, in how many
   * demos), then carries each repeat's Review mark, note and Kill Range onto
   * its kept highlight when that has none (applyRepeatWork), once per repeat
   * per session, and calls onCarried when any changed. Runs after
   * the queue changes (a project load, a scan, any edit). Returns how many
   * highlights got work.
   */
  function applyNewRepeats() {
    const found = current();
    if (found !== logged && (found.repeats.size > 0 || logged.repeats.size > 0)) {
      const pieces = [...found.repeats.values()].filter((r) => r.piece).length;
      log(STRINGS.SAME_HIGHLIGHT.foundLog(found.repeats.size, found.demos, pieces, found.ms));
    }
    logged = found;
    const changed = [];
    found.repeats.forEach((r, streak) => {
      if (carried.has(streak)) return;
      carried.add(streak);
      if (applyRepeatWork(streak, r)) changed.push(r.kept);
    });
    if (changed.length) {
      changed.forEach(updateStreakVisuals);
      log(STRINGS.SAME_HIGHLIGHT.carriedLog(changed.length));
      onCarried();
    }
    return changed.length;
  }

  return { current, repeatOf, reviewSkipKeys, applyNewRepeats };
}
