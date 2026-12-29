// demos_tick_bar.js
// The bar over the new look's demo list (demos_page.js): the box that ticks every
// demo shown, how many are ticked, Review, and beside it the review's options in a
// panel under the bar. The boxes and the Review button are today's own, moved.

import { borrow, button, el, find, icon, panelOf, retext } from './shell_nodes.js';
import { buildLikelyKeeps } from './likely_keeps_panel.js';
import { tickText } from './demos_page_logic.js';
import { getCheckedDemoPaths, getVisibleDemos } from './master_pane.js';
import { isHltvHighlight, REVIEW_COVERS } from './review_queue.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

const OPTIONS_ICON = 'M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M16 4v4M8 10v4M16 16v4';

const hasHltv = (demo) => demo.is_pov === false || (demo.streaks || []).some((s) => isHltvHighlight(demo, s));

/**
 * Builds the bar and its panel into `parent`, which is in the page. `getDemos()` is the queue,
 * `reviewMode` is review_mode.js's, whose count the Review button says; `persist()` saves the
 * settings file; `undo` collects what puts today's controls back.
 * @returns {{ refresh: () => void }}  refresh() after each draw of the list and
 *   each change of the ticks.
 */
export function buildTickBar(parent, { getDemos, reviewMode, persist, undo }) {
  const bar = el('div', 'demos-tick-bar');
  bar.setAttribute('role', 'toolbar');
  bar.setAttribute('aria-label', S.TICK_BAR_LABEL);
  parent.append(bar);
  const tickAll = find('#master-select-all-cb');
  const { title } = tickAll;
  tickAll.title = S.TICK_ALL_TITLE;
  undo.push(borrow(tickAll, bar), () => { tickAll.title = title; });
  const words = el('div', 'demos-tick-words');
  const ticks = el('span');
  // Which marks a review plays, while it isn't all of them.
  const plays = el('span', 'demos-tick-plays');
  words.append(ticks, plays);
  bar.append(words);

  const review = find('#review-highlights-btn');
  undo.push(borrow(review, bar), retext(review, S.reviewButton(0)));

  const panel = el('div', 'demos-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.REVIEW_OPTIONS_LABEL);
  const toggle = button('demos-control demos-icon-btn', '', { title: S.REVIEW_OPTIONS_TITLE });
  toggle.setAttribute('aria-label', S.REVIEW_OPTIONS_LABEL);
  toggle.append(icon(OPTIONS_ICON));
  panelOf(toggle, panel);
  bar.append(toggle);

  const covers = find('#review-covers-select');
  const coversRow = el('label', 'demos-option', S.REVIEW_PLAYS);
  undo.push(borrow(covers, coversRow));
  // Only an HLTV demo has other players to choose from and an order to play them in.
  const hltvRows = el('div', 'demos-hltv');
  ['#review-hltv-select', '#review-hltv-pick', '#review-hltv-chips', '#review-order-select'].forEach((id) => {
    const control = find(id);
    undo.push(borrow(control.closest('label') ?? control, hltvRows));
  });
  panel.append(coversRow);
  const likely = buildLikelyKeeps(panel, { covers, getDemos, persist, onChange: refresh, undo });
  toggle.addEventListener('click', likely.comeIntoView);
  panel.append(hltvRows);
  ['#review-tick-yes-cb', '#review-fast-forward-cb'].forEach((id) => undo.push(borrow(find(id).closest('label'), panel)));
  parent.append(panel);

  const names = () => hltvRows.querySelectorAll('.review-hltv-chip > span');
  undo.push(() => names().forEach((name) => name.removeAttribute('title')));

  function refresh() {
    const demos = getDemos();
    const ticked = getCheckedDemoPaths();
    const shown = getVisibleDemos().map((d) => d.path);
    // The count goes by a loaded project's player at once, so the box has to show
    // them too. Not while it is in use: an open list would close.
    if (!hltvRows.contains(document.activeElement)) reviewMode.fillPlayers();
    ticks.textContent = tickText({ ticked, shown, total: demos.length });
    plays.textContent = covers.value === REVIEW_COVERS.ALL ? '' : S.reviewPlays(covers.selectedOptions[0]?.textContent ?? '');
    review.textContent = demos.length ? S.reviewButton(reviewMode.countNow()) : STRINGS.REVIEW.BUTTON;
    hltvRows.hidden = !demos.some(hasHltv);
    // A picked player's names are cut to a line. Over the chip's own tooltip, so with it.
    names().forEach((name) => { name.title = [name.textContent, name.parentElement.title].filter(Boolean).join('\n'); });
    likely.refresh();
  }
  // The marks and HLTV boxes there change what a review plays, and none of them draws the list. The
  // picker's own listeners are on the boxes, so they have run by the time it gets here.
  panel.addEventListener('change', refresh);
  hltvRows.addEventListener('click', refresh);
  // The box is not filled while it is in use, so it catches up when it is left.
  hltvRows.addEventListener('focusout', refresh);
  return { refresh };
}
