// queue_same_highlights.js
// The queue's repeat highlights (#1584): which highlights another copy of
// their recording in the queue also has (same_highlight.js decides), for
// Highlight Details' notes, Select All, the Review column's counts and
// Review to skip.
//
// Worked out when asked and kept until the queue's demos change (a scan,
// a rescan, a removal or a project load replace demo objects or their
// highlight lists), never stored in the project and never written onto a
// highlight: the copies can come and go between sessions, and a stale
// answer would hide a highlight whose other copy is gone.

import { matchCopies, resolveCopies, workSignature } from './same_highlight.js';
import { streakUid } from './take_index.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

/** The lookups with no copies known, for a pane or a review wired without
 *  this module (tests, harnesses). */
export const NO_SAME_HIGHLIGHTS = Object.freeze({
  repeatOf: () => null,
  conflictOf: () => null,
  answeredElsewhereOf: () => null,
  markOf: (streak) => streak.curation,
  reviewSkips: () => new Map(),
  holds: () => false,
});

const NONE = Object.freeze({
  repeats: new Map(), conflicts: new Map(), answeredElsewhere: new Map(), demos: 0, ms: 0,
});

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
 *   log(line) the activity log (tests pass their own);
 *   now() the clock in ms.
 * @returns {{ current, repeatOf, conflictOf, answeredElsewhereOf, markOf, reviewSkips, logChanges, holds }}
 */
export function createQueueSameHighlights({ getDemos, log = logFrontendEvent, now = () => Date.now() }) {
  let shape = [];
  let groups = [];
  let matchMs = 0;
  let signature = null;
  let result = NONE;
  // Checked once per turn of the event loop: a draw of the whole queue asks
  // once per highlight, and the queue only changes between turns, or
  // with its list: the one checked this turn, or null.
  let checked = null;
  // The counts the activity log last heard (null: none yet), so each change is logged once.
  let logged = null;

  /** The queue's repeats as they are now (findSameHighlights' result). The
   *  matching runs again when the queue's demos change; which copy is kept,
   *  when the owner's work or answers on a matched highlight change. */
  function current() {
    const demos = getDemos() || [];
    if (checked === demos) return result;
    checked = demos;
    queueMicrotask(() => { checked = null; });
    const shapeNow = shapeOf(demos);
    if (!sameShape(shapeNow, shape)) {
      const startedAt = now();
      shape = shapeNow;
      groups = matchCopies(demos);
      matchMs = now() - startedAt;
      signature = null;
    }
    const signatureNow = workSignature(groups);
    if (signatureNow !== signature) {
      signature = signatureNow;
      result = groups.length ? { ...resolveCopies(groups), ms: matchMs } : NONE;
    }
    return result;
  }

  /** The repeat entry for `streak`, or null when it is no repeat. */
  const repeatOf = (streak) => current().repeats.get(streak) || null;
  /** The other copy of a highlight whose mark or note differs there, or null. */
  const conflictOf = (streak) => current().conflicts.get(streak) || null;
  /** The answer a repeat of this kept highlight was given, `{ differ }` when
   *  its repeats were marked differently, or null. */
  const answeredElsewhereOf = (streak) => current().answeredElsewhere.get(streak) || null;

  /** A highlight's Review mark as Review's box reads it: its own, else the
   *  mark shown on it from another copy (answeredElsewhereOf), so a kept
   *  highlight answered on its other copy isn't asked again. None when its
   *  other copies were marked differently (#1590). Writes nothing. */
  const markOf = (streak) => streak.curation || answeredElsewhereOf(streak)?.curation || undefined;

  /** Review key (streakUid) -> the kept highlight's key, for every repeat
   *  not ticked for capture: review_queue.js's dropRepeats leaves one out
   *  only when that kept highlight is in the same review. One ticked by
   *  hand is reviewed on purpose. */
  function reviewSkips() {
    const skips = new Map();
    current().repeats.forEach((r, streak) => {
      if (streak.selected !== true) skips.set(streakUid(r.demo.path, streak), streakUid(r.keptDemo.path, r.kept));
    });
    return skips;
  }

  /** Logs the counts once each time they change (after a load, a scan or an
   *  answer that changes which copy is kept). */
  function logChanges() {
    const found = current();
    const pieces = [...found.repeats.values()].filter((r) => r.piece).length;
    const differ = [...found.answeredElsewhere.values()].filter((a) => a.differ).length;
    const counts = { highlights: found.repeats.size, demos: found.demos, pieces, conflicts: found.conflicts.size, differ };
    const key = JSON.stringify(counts);
    if (key === logged) return;
    const nothing = counts.highlights === 0 && counts.conflicts === 0;
    if (!nothing || logged !== null) log(STRINGS.SAME_HIGHLIGHT.foundLog({ ...counts, ms: found.ms }));
    logged = nothing && logged === null ? null : key;
  }

  /** Whether `streak` is still one of the queue's highlights: a rescan or a
   *  project load replaces them all (#1590). */
  const holds = (streak) => (getDemos() || []).some((d) => (d.streaks || []).includes(streak));

  return { current, repeatOf, conflictOf, answeredElsewhereOf, markOf, reviewSkips, logChanges, holds };
}
