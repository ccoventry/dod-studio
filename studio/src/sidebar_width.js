// sidebar_width.js
// The new look's sidebar at full width or only its icons (`shell-thin` on the root,
// new_ui.css). A line at its foot switches between them, and the choice holds the next
// time Studio starts. A window too narrow for the full one always gets the icons, with no
// line to switch: it gives back the chosen width once there is room again.

import { STRINGS } from './strings.js';
import { sidebarItem } from './sidebar_item.js';

const STORE_KEY = 'dodstudio.sidebarCollapsed';
/** The width up to which new_ui.css's narrow windows go. */
const NARROW_WINDOW = '(max-width: 1150px)';
const COLLAPSE_ICON = 'M4 5h16v14H4zM9 5v14M16 9l-3 3 3 3';
const EXPAND_ICON = 'M4 5h16v14H4zM9 5v14M13 9l3 3-3 3';

function readStored() {
  try { return localStorage.getItem(STORE_KEY) === 'true'; } catch { return false; }
}

function store(collapsed) {
  try { localStorage.setItem(STORE_KEY, String(collapsed)); } catch { /* storage unavailable */ }
}

/** Puts the line at the end of `foot` and gives the sidebar its width; the answer
 *  takes both back. */
export function startSidebarWidth(foot) {
  const root = document.documentElement;
  const narrow = window.matchMedia(NARROW_WINDOW);
  let collapsed = readStored();

  const line = sidebarItem({
    label: STRINGS.NEW_UI.COLLAPSE_SIDEBAR,
    iconPath: COLLAPSE_ICON,
    onPick: () => {
      collapsed = !collapsed;
      store(collapsed);
      draw();
    },
  });
  line.dataset.action = 'sidebar-width';

  function draw() {
    const label = collapsed ? STRINGS.NEW_UI.EXPAND_SIDEBAR : STRINGS.NEW_UI.COLLAPSE_SIDEBAR;
    line.title = label;
    line.setAttribute('aria-label', label);
    line.querySelector('.shell-item-label').textContent = label;
    line.querySelector('path').setAttribute('d', collapsed ? EXPAND_ICON : COLLAPSE_ICON);
    // Hidden, it would drop the keyboard's place: the line above it takes it.
    if (narrow.matches && document.activeElement === line) line.previousElementSibling.focus();
    line.hidden = narrow.matches;
    root.classList.toggle('shell-thin', collapsed || narrow.matches);
  }

  foot.append(line);
  draw();
  narrow.addEventListener('change', draw);
  return () => {
    narrow.removeEventListener('change', draw);
    line.remove();
    root.classList.remove('shell-thin');
  };
}
