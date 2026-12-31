// filters_on_row.js
// The line of the filters that are on, for the new look's lists that have a Filters
// panel (demos_filters.js, clips_filters.js): each in words with a ×, and a press on one
// takes it off. Its classes are demos_page.css's.

import { button, el } from './shell_nodes.js';

/**
 * @param {object} app  label, the line's own name; removeLabel(filter) what a screen
 *   reader says of one; onRemove() after one was taken off.
 * @returns {{ row: HTMLElement, refresh: (on) => void }}  refresh() with the filters that
 *   are on, as `{ label, clear }`.
 */
export function buildOnRow({ label: rowLabel, removeLabel, onRemove }) {
  const row = el('div', 'demos-filters-on');
  row.setAttribute('role', 'group');
  row.setAttribute('aria-label', rowLabel);
  // The labels it shows now, and what is on, for a word that outlives a redraw.
  let shown = '';
  let now = [];

  function word({ label }) {
    const node = button('demos-filter-on', '', {
      onClick: () => {
        now.find((filter) => filter.label === label)?.clear();
        onRemove();
      },
    });
    node.setAttribute('aria-label', removeLabel(label));
    // One line, however many names a player used: the rest is in the tooltip.
    node.title = label;
    const cross = el('span', 'demos-filter-x', '×');
    cross.setAttribute('aria-hidden', 'true');
    node.append(el('span', 'demos-filter-text', label), cross);
    return node;
  }

  function refresh(on) {
    now = on;
    row.hidden = on.length === 0;
    // Left alone while the same filters are on, so a redraw takes no focus.
    const labels = on.map((f) => f.label).join('\n');
    if (labels !== shown) row.replaceChildren(...on.map(word));
    shown = labels;
  }
  return { row, refresh };
}
