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
 * @param {Function} app.removeUnderHeading  queue_actions.js's (paths, heading)
 */
export function startQueueHeadingMenu(tableBody, { startReview, removeUnderHeading }) {
  const S = STRINGS.WORKSPACE;
  startRowMenu(tableBody, '.queue-match-header', (row) => {
    const { paths, text } = underHeading(row);
    return {
      label: STRINGS.CONTEXT_MENU.label(text),
      items: [
        { label: S.headingReview(paths.length), onSelect: () => startReview(paths, { covers: find('#review-covers-select').value }) },
        { separator: true },
        { label: S.headingRemove(paths.length), danger: true, onSelect: () => removeUnderHeading(paths, text) },
      ],
    };
  });
}
