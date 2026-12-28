// switch_undo.js
// Takes back a switch to a better copy (#1584, queue_covered_demos.js's switchCopy):
// what the switch put on the staying copy's highlights and in the take index, and
// nothing the user changed since.
//
// Pure: it changes the objects it is given, and nothing on the page, the disk or the queue.

import { allHighlights, highlightsSetAside, keepSetAside } from './set_aside.js';

const copyOf = (object) => ({ ...object });

/** What a switch can change, as it is now: the highlights of `demos` and the take index's lists. */
export function rememberWork(demos, takeIndex) {
  return {
    highlights: new Map(demos.flatMap(allHighlights).map((streak) => [streak, copyOf(streak)])),
    setAside: new Map(demos.map((demo) => [demo, [...highlightsSetAside(demo)]])),
    takes: copyOf(takeIndex),
  };
}

/** Puts back each value of `target` that the switch changed and nobody has since. */
function putBack(target, before, after) {
  new Set([...Object.keys(before), ...Object.keys(after)]).forEach((key) => {
    if (before[key] === after[key] || target[key] !== after[key]) return;
    if (key in before) target[key] = before[key];
    else delete target[key];
  });
}

/** Takes `before` to `after` back, both rememberWork's of the same demos. */
export function undoWork(before, after, takeIndex) {
  before.highlights.forEach((was, streak) => putBack(streak, was, after.highlights.get(streak) ?? copyOf(streak)));
  before.setAside.forEach((list, demo) => keepSetAside(demo, list));
  putBack(takeIndex, before.takes, after.takes);
}

/** On how many highlights the switch put a mark and a note: `{ marks, notes }`. */
export function broughtAlong(before, demo) {
  const got = (key) => (demo.streaks || []).filter((streak) => (streak[key] || '') !== (before.highlights.get(streak)?.[key] || '')).length;
  return { marks: got('curation'), notes: got('notes') };
}
