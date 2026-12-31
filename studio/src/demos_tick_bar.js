// demos_tick_bar.js
// The line over the new look's demo cards (demos_page.js): the box that ticks every demo
// shown, how many demos and highlights those are, or how many are ticked, and the
// highlights' Review marks added up. The box is today's own, moved.

import { borrow, el, find } from './shell_nodes.js';
import { tickText, totalsText } from './demos_page_logic.js';
import { getCheckedDemoPaths } from './master_pane.js';
import { countsSpan } from './queue_counts.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

/**
 * Builds the line in front of `list`; `undo` collects what puts today's box back.
 * @returns {{ refresh: Function }}  refresh({ shown, totals, total }) after each draw of the
 *   list and each change of the ticks: the demos shown, their totals (queue_totals.js) and
 *   how many are queued.
 */
export function buildTickBar(list, undo) {
  const bar = el('div', 'demos-tick-bar');
  bar.setAttribute('role', 'group');
  bar.setAttribute('aria-label', S.TICK_BAR_LABEL);
  list.before(bar);
  const tickAll = find('#master-select-all-cb');
  const { title } = tickAll;
  tickAll.title = S.TICK_ALL_TITLE;
  undo.push(() => bar.remove(), () => { tickAll.title = title; }, borrow(tickAll, bar));
  const words = el('span', 'demos-tick-words');
  const marks = el('span', 'demos-tick-marks');
  bar.append(words, marks);

  function refresh({ shown, totals, total }) {
    const ticked = getCheckedDemoPaths();
    words.textContent = ticked.length ? tickText({ ticked, shown: shown.map((d) => d.path), total }) : totalsText({ totals, total });
    words.title = totalsText({ totals, total });
    marks.replaceChildren(...(totals.demos ? [countsSpan(totals.review, { label: S.KEY_LABEL, letters: true })] : []));
    bar.hidden = total === 0;
  }
  return { refresh };
}
