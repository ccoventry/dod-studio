// sidebar_item.js
// One line of the new look's sidebar (page_shell.js): an icon and a label.

import { el, icon } from './shell_nodes.js';

/** A line of the sidebar. Its label is its tooltip too, for the narrow sidebar's
 *  icons, unless `title` says more. */
export function sidebarItem({ label, iconPath, title = label, onPick }) {
  const button = el('button', 'shell-item');
  button.type = 'button';
  button.title = title;
  button.setAttribute('aria-label', label);
  button.append(icon(iconPath), el('span', 'shell-item-label', label));
  button.addEventListener('click', onPick);
  return button;
}
