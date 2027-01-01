// set_aside.js
// The highlights with work on them that a demo's last scan didn't have
// (`demo.setAside`, saved in the project with the row, #1972). A file damaged
// on disk can scan with fewer highlights, or none: what the user did on the
// others stays here, out of the lists, until a scan matches them again
// (rescan_carry.js), Repair or Split Maps does (split_carry.js), or the whole
// demo is added beside the damaged one (queue_covered_demos.js).

import { CUT_FRAME_TOLERANCE, KILL_TIME_TOLERANCE_SECONDS, hasKillClock } from './kill_clock.js';

/** No kill is made this early in a demo: a time below it is a clock that
 *  doesn't run, which a file with a single kill can't show otherwise. */
const FIRST_KILL_SECONDS = 1;

export function highlightsSetAside(demo) {
  return demo?.setAside || [];
}

/** Every highlight a demo has, listed or set aside: for what holds for both,
 *  such as the takes captured from them. */
export function allHighlights(demo) {
  return [...(demo?.streaks || []), ...highlightsSetAside(demo)];
}

/** Makes `highlights` the ones set aside with `demo`. */
export function keepSetAside(demo, highlights) {
  if (highlights.length > 0) demo.setAside = highlights;
  else delete demo.setAside;
}

/**
 * `found`, the matches by kills for a row's own work or work set aside, with
 * only those within the recording it was made on: a row can hold work of two
 * demos that were at its path in turn, and a highlight of one or two kills fits another demo, or
 * another moment of its own, easily. Proof is a kill at the same tick, give or
 * take what a cut moves it by, or at the same time, which Repair keeps where
 * it moves the ticks, when the file's clock runs (#920). The rest stays set
 * aside. Work or a file (`key`) from before keys were kept goes by its kills
 * alone. `isProven(match)` says of one that it is shown some other way.
 */
export function withinRecording(found, key, isProven = () => false) {
  const isSameKill = (hasClock, [tick, secs], [otherTick, otherSecs]) => Math.abs(otherTick - tick) <= CUT_FRAME_TOLERANCE
    || (hasClock && secs >= FIRST_KILL_SECONDS && Math.abs(otherSecs - secs) <= KILL_TIME_TOLERANCE_SECONDS);
  const isWithin = (match) => {
    const { from, to, piece, exact } = match;
    if (exact || !from.source_key || !key || isProven(match)) return true;
    const hasClock = hasKillClock(piece);
    return (from.kills || []).some((kill) => (to.kills || []).some((other) => isSameKill(hasClock, kill, other)));
  };
  return {
    carried: found.carried.filter(isWithin),
    uncarried: [...found.uncarried, ...found.carried.filter((c) => !isWithin(c)).map(({ from }) => ({ from }))],
  };
}

/** How many of `result.joined` left part of the set-aside work out, as the
 *  highlight has its own (`behind`, set_aside_work.js). */
export function gaveWayCount(result) {
  return result.joined.filter((j) => j.behind?.length > 0).length;
}

/**
 * Adds `aside`, `{ carried, uncarried }` for the highlights set aside, to
 * `result`, the same for the demo's own: onto a highlight in `taken` (it has
 * work that came later) they are `joined` instead of carried. Fills in
 * `result.setAside`, all that found no match, and `result.withWork`, which
 * leaves out those of `aside` not matched: they were set aside before with
 * this demo, and aren't news.
 */
export function addSetAside(result, aside, taken) {
  result.joined = [];
  aside.carried.forEach((c) => {
    (taken.has(c.to) ? result.joined : result.carried).push(c);
    taken.add(c.to);
  });
  result.setAside = [...result.uncarried, ...aside.uncarried].map((u) => u.from);
  result.withWork = result.carried.length + result.joined.length + result.uncarried.length;
  return result;
}
