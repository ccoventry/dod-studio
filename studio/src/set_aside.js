// set_aside.js
// The highlights with work on them that a demo's last scan didn't have
// (`demo.setAside`, saved in the project with the row, #1972). A file damaged
// on disk can scan with fewer highlights, or none: what the user did on the
// others stays here, out of the lists, until a scan matches them again
// (rescan_carry.js), Repair or Split Maps does (split_carry.js), or the whole
// demo is added beside the damaged one (queue_covered_demos.js).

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
 * leaves out those set aside before and still not matched: they aren't news.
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
