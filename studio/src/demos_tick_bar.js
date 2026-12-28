// demos_tick_bar.js
// The bar over the new look's demo list (demos_page.js): the box that ticks every
// demo shown, how many are ticked, Review, and beside it the review's options in a
// panel under the bar. The boxes and the Review button are today's own, moved.

import { borrow, el, icon, retext } from './shell_nodes.js';
import { tickText } from './demos_page_logic.js';
import { getCheckedDemoPaths, getVisibleDemos } from './master_pane.js';
import { isHltvHighlight, REVIEW_COVERS } from './review_queue.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

const OPTIONS_ICON = 'M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M16 4v4M8 10v4M16 16v4';

const box = (id) => document.querySelector(id);

const hasHltv = (demo) => demo.is_pov === false || (demo.streaks || []).some((s) => isHltvHighlight(demo, s));

/**
 * Builds the bar and its panel into `parent`, which is in the page. `getDemos()` is the queue; `undo`
 * collects what puts today's controls back.
 * @returns {{ refresh: () => void }}  refresh() after each draw of the list and
 *   each change of the ticks.
 */
export function buildTickBar(parent, { getDemos, undo }) {
  const bar = el('div', 'demos-tick-bar');
  bar.setAttribute('role', 'toolbar');
  bar.setAttribute('aria-label', S.TICK_BAR_LABEL);
  parent.append(bar);
  undo.push(borrow(box('#master-select-all-cb'), bar));
  const words = el('div', 'demos-tick-words');
  const ticks = el('span');
  // Which marks a review plays, while it isn't all of them.
  const plays = el('span', 'demos-tick-plays');
  words.append(ticks, plays);
  bar.append(words);

  const review = box('#review-highlights-btn');
  undo.push(borrow(review, bar), retext(review, S.reviewButton(0)));

  const panel = el('div', 'demos-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.REVIEW_OPTIONS_LABEL);
  panel.hidden = true;
  const toggle = el('button', 'demos-control demos-icon-btn');
  toggle.type = 'button';
  toggle.title = S.REVIEW_OPTIONS_TITLE;
  toggle.setAttribute('aria-label', S.REVIEW_OPTIONS_LABEL);
  toggle.setAttribute('aria-expanded', 'false');
  toggle.append(icon(OPTIONS_ICON));
  toggle.addEventListener('click', () => {
    panel.hidden = !panel.hidden;
    toggle.setAttribute('aria-expanded', String(!panel.hidden));
  });
  bar.append(toggle);

  const covers = box('#review-covers-select');
  const coversRow = el('label', 'demos-option', S.REVIEW_PLAYS);
  undo.push(borrow(covers, coversRow));
  // Only an HLTV demo has other players to choose from and an order to play them in.
  const hltvRows = el('div', 'demos-hltv');
  ['#review-hltv-select', '#review-hltv-pick', '#review-hltv-chips', '#review-order-select'].forEach((id) => {
    const control = box(id);
    undo.push(borrow(control.closest('label') ?? control, hltvRows));
  });
  panel.append(coversRow, hltvRows);
  ['#review-tick-yes-cb', '#review-fast-forward-cb'].forEach((id) => undo.push(borrow(box(id).closest('label'), panel)));
  parent.append(panel);

  function refresh() {
    const demos = getDemos();
    const ticked = getCheckedDemoPaths();
    ticks.textContent = tickText({ ticked, shown: getVisibleDemos().map((d) => d.path), total: demos.length });
    plays.textContent = covers.value === REVIEW_COVERS.ALL ? '' : S.reviewPlays(covers.selectedOptions[0]?.textContent ?? '');
    review.textContent = S.reviewButton(ticked.length);
    hltvRows.hidden = !demos.some(hasHltv);
  }
  covers.addEventListener('change', refresh);
  undo.push(() => covers.removeEventListener('change', refresh));
  return { refresh };
}
