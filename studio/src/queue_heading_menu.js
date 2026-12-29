// queue_heading_menu.js
// The right-click menu of a group's heading in the demo queue (#1111): review
// or remove every demo shown under it. Remove is last, apart, and always asks
// first: a heading can cover hundreds of demos.

import { startRowMenu } from './row_menu.js';
import { underHeading } from './queue_heading.js';
import { find } from './shell_nodes.js';
import { STRINGS } from './strings.js';

/**
 * @param {Element} tableBody  the queue's rows, headings among them
 * @param {Function} app.startReview  review_mode.js's startReview(paths, opts)
 * @param {Function} app.inQueueOrder  master_pane.js's, the order Review plays
 * @param {Function} app.removeUnderHeading  queue_actions.js's (paths, heading)
 * @param {object} app.batchGuard  batch_guard.js's: no demo leaves during a batch (#1085)
 */
export function startQueueHeadingMenu(tableBody, { startReview, inQueueOrder, removeUnderHeading, batchGuard }) {
  const S = STRINGS.WORKSPACE;
  startRowMenu(tableBody, '.queue-match-header', (row) => {
    const { paths, label } = underHeading(row);
    // Every demo of it is a part of a group drawn under another heading.
    if (paths.length === 0) return null;
    return {
      label: STRINGS.CONTEXT_MENU.label(label),
      items: [
        { label: S.headingReview(paths.length), onSelect: () => startReview(inQueueOrder(paths), { covers: find('#review-covers-select').value }) },
        { separator: true },
        {
          label: S.headingRemove(paths.length), danger: true, disabled: batchGuard.heldReason(),
          onSelect: () => { if (!batchGuard.refuseDuringBatch()) removeUnderHeading(paths, label); },
        },
      ],
    };
  });
}
