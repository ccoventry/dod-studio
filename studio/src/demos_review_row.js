// demos_review_row.js
// The Review button of the new look's Demos page (demos_page.js), which says how many
// highlights it plays, and beside it the review's options in a panel under it. The boxes
// and the button are today's own, moved. "Tick Yes for capture" isn't among them: a Yes
// is a Keep, which goes to the Clips page ticked (highlights_side.js).

import { borrow, button, el, find, icon, panelOf, retext } from './shell_nodes.js';
import { buildLikelyKeeps } from './likely_keeps_panel.js';
import { isHltvHighlight, REVIEW_COVERS } from './review_queue.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

const OPTIONS_ICON = 'M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M16 4v4M8 10v4M16 16v4';

const hasHltv = (demo) => demo.is_pov === false || (demo.streaks || []).some((s) => isHltvHighlight(demo, s));

/**
 * Builds the row and its panel into `parent`, which is in the page. `getDemos()` is the queue,
 * `reviewMode` is review_mode.js's, whose count the Review button says; `persist()` saves the
 * settings file; `undo` collects what puts today's controls back.
 * @returns {{ refresh: () => void }}  refresh() after each draw of the list and
 *   each change of the ticks.
 */
export function buildReviewRow(parent, { getDemos, reviewMode, persist, undo }) {
  const row = el('div', 'demos-review-row');
  parent.append(row);
  const review = find('#review-highlights-btn');
  undo.push(borrow(review, row), retext(review, S.reviewButton(0)), () => review.classList.remove('is-empty'));

  const panel = el('div', 'demos-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.REVIEW_OPTIONS_LABEL);
  const toggle = button('demos-control demos-icon-btn', '', { title: S.REVIEW_OPTIONS_TITLE });
  toggle.setAttribute('aria-label', S.REVIEW_OPTIONS_LABEL);
  toggle.append(icon(OPTIONS_ICON));
  panelOf(toggle, panel);
  row.append(toggle);
  // Which marks a review plays, while it isn't all of them.
  const plays = el('p', 'demos-review-plays');
  row.append(plays);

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
  undo.push(borrow(find('#review-fast-forward-cb').closest('label'), panel));
  parent.append(panel);

  const names = () => hltvRows.querySelectorAll('.review-hltv-chip > span');
  undo.push(() => names().forEach((name) => name.removeAttribute('title')));

  function refresh() {
    const demos = getDemos();
    // The count goes by a loaded project's player at once, so the box has to show
    // them too. Not while it is in use: an open list would close.
    if (!hltvRows.contains(document.activeElement)) reviewMode.fillPlayers();
    plays.textContent = covers.value === REVIEW_COVERS.ALL ? '' : S.reviewPlays(covers.selectedOptions[0]?.textContent ?? '');
    const highlights = demos.length ? reviewMode.countNow() : 0;
    review.textContent = demos.length ? S.reviewButton(highlights) : STRINGS.REVIEW.BUTTON;
    // Grey, not disabled: a press says why there is nothing to play.
    review.classList.toggle('is-empty', highlights === 0);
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
