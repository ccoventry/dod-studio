// row_menu_button.js
// The ⋯ that opens a row's own right-click menu, under itself: a demo's card
// (demo_card.js) and a group's heading (queue_heading.js) in the new look.

import { button } from './shell_nodes.js';

/** The ⋯ of `row`, called `name` for its tooltip and a screen reader. */
export function rowMenuButton(row, name) {
  const more = button('demo-card-menu', '⋯', { title: name });
  more.setAttribute('aria-label', name);
  more.setAttribute('aria-haspopup', 'menu');
  more.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    // Pressed by key: the row's own Menu key, which starts on the first item.
    if (e.detail === 0) {
      row.dispatchEvent(new KeyboardEvent('keydown', { key: 'ContextMenu', bubbles: true, cancelable: true }));
      return;
    }
    const box = more.getBoundingClientRect();
    row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: box.left, clientY: box.bottom }));
  });
  return more;
}
