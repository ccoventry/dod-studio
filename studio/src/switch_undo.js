// switch_undo.js
// Takes back a switch to a better copy (#1584, copy_switch.js): what the switch put on
// the staying copy's highlights and in the take index, and nothing the user changed since.
// After two switches to one copy, undoing the first takes back a mark both brought: the
// demo that is put back still has it.
//
// Pure: it changes the objects it is given, and nothing on the page, the disk or the queue.

import { allHighlights, highlightsSetAside, keepSetAside } from './set_aside.js';

/** Fields that are one value together: half of one put back would be a value nobody set. */
const TOGETHER = [['start_index', 'end_index'], ['status', 'statusByHand']];

const copyOf = (object) => ({ ...object });
const sameList = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);

/** What a switch can change, as it is now: the highlights of `demos` and the take index's lists. */
export function rememberWork(demos, takeIndex) {
  return {
    highlights: new Map(demos.flatMap(allHighlights).map((streak) => [streak, copyOf(streak)])),
    setAside: new Map(demos.map((demo) => [demo, [...highlightsSetAside(demo)]])),
    takes: new Map(Object.entries(takeIndex).map(([key, uids]) => [key, [...uids]])),
  };
}

/** Puts back each value of `streak` that the switch changed and nobody has since. */
function putBack(streak, before, after) {
  const alone = [...new Set([...Object.keys(before), ...Object.keys(after)])]
    .filter((key) => !TOGETHER.flat().includes(key)).map((key) => [key]);
  [...TOGETHER, ...alone].forEach((keys) => {
    if (keys.every((key) => before[key] === after[key]) || keys.some((key) => streak[key] !== after[key])) return;
    keys.forEach((key) => {
      if (key in before) streak[key] = before[key];
      else delete streak[key];
    });
  });
}

/** Gives each take back the highlights that the switch took it from. The list can have
 *  changed since, by another switch or a repair: only this one's names are swapped back,
 *  and only while they are all there. */
function takesBack(takeIndex, before, after) {
  before.forEach((was, key) => {
    const became = after.get(key) ?? [];
    const lost = was.filter((uid) => !became.includes(uid));
    const got = became.filter((uid) => !was.includes(uid));
    const now = takeIndex[key];
    if (lost.length === 0 || !now || !got.every((uid) => now.includes(uid))) return;
    takeIndex[key] = [...new Set([...now.filter((uid) => !got.includes(uid)), ...lost])];
  });
}

/** Takes `before` to `after` back, both rememberWork's of the same demos. */
export function undoWork(before, after, takeIndex) {
  before.highlights.forEach((was, streak) => putBack(streak, was, after.highlights.get(streak) ?? copyOf(streak)));
  before.setAside.forEach((list, demo) => {
    if (sameList(highlightsSetAside(demo), after.setAside.get(demo) ?? [])) keepSetAside(demo, list);
  });
  takesBack(takeIndex, before.takes, after.takes);
}

/** On how many highlights the switch put a mark and a note: `{ marks, notes }`. */
export function broughtAlong(before, demo) {
  const got = (key) => (demo.streaks || []).filter((streak) => (streak[key] || '') !== (before.highlights.get(streak)?.[key] || '')).length;
  return { marks: got('curation'), notes: got('notes') };
}
