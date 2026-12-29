// look_list.js
// Puts another look's list of highlights (detail_pane.js's setDetailLook) into Highlight
// Details, under the demo's warning and an HLTV demo's Player box, over the rows after its
// damage. What is there already and still right isn't taken out of the page: a take, a
// render or a review's answer draws the open demo again while something in it is typed,
// picked or has the focus.

import { playersOf } from './detail_player_filter.js';

/** `makeBar(hltvDemo)` builds the bar with the Player box. */
export function createLookList(makeBar) {
  // The last bar, `{ demo, players, node }`.
  let kept = null;

  /** The bar for `demo`, or null for none: the one there is while its players and the one
   *  `picked` are the same. A new one shuts its list and drops the focus. */
  function barOf(demo, picked) {
    if (!demo) return null;
    const listed = playersOf(demo);
    const players = JSON.stringify(listed);
    // One picked in another demo, who isn't in this one, leaves the box at everyone.
    const says = listed.some(({ name }) => name === picked) ? picked : '';
    const isRight = kept?.demo === demo && kept.players === players && kept.node.querySelector('select').value === says;
    if (!isRight) kept = { demo, players, node: makeBar(demo) };
    return kept.node;
  }

  function fill(container, { list, warning, after, hltvDemo, picked }) {
    const bar = barOf(hltvDemo, picked);
    // The same list is of the same demos, so an equal warning's button is for them too. Only
    // while it has the focus: a new one asks again what a repair can do.
    const top = container.contains(list) ? container.firstElementChild : null;
    const said = warning && top?.contains(document.activeElement) && top.isEqualNode(warning) ? top : warning;
    [...container.childNodes].forEach((node) => { if (![said, bar, list, after].includes(node)) node.remove(); });
    // Only what isn't there yet: a node put in its own place again loses the focus too.
    if (after && !container.contains(after)) container.append(after);
    if (!container.contains(list)) container.insertBefore(list, after);
    if (bar && !container.contains(bar)) list.before(bar);
    if (said && !container.contains(said)) container.prepend(said);
  }

  return { fill };
}
