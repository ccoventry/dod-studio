// project_menus.js
// The right-click menus of a project's file (#1111): a line of File → Open
// Recent, and the project's name at the top of the new look's sidebar.

import { SUBMENU_OPEN_CLASS } from './app_menu.js';
import { copyOfDemo, createDemoFileActions } from './demo_menu_actions.js';
import { fileNameOf } from './path_display.js';
import { startRowMenu } from './row_menu.js';
import { STRINGS } from './strings.js';

/**
 * The items every project's file has. `why` is what keeps it from being found
 * in its folder, or false; without a `path` neither can work.
 */
export function projectFileItems(path, why, { openFolder, copyPath }) {
  const S = STRINGS.CONTEXT_MENU;
  const unsaved = !path && STRINGS.NAV.PROJECT_NOT_SAVED;
  return [
    { label: S.OPEN_FOLDER, disabled: unsaved || why, onSelect: () => openFolder(path) },
    { label: S.COPY_PATH, disabled: unsaved, onSelect: () => copyPath(path) },
  ];
}

/**
 * @param {object} app  forget(path) recent_projects.js's, which takes a line
 *   off Open Recent, and currentPath() the open project's file, or null
 */
export function startProjectMenus({ forget, currentPath }) {
  const S = STRINGS.CONTEXT_MENU;
  const file = createDemoFileActions(async () => true);
  const act = {
    openFolder: (path) => file.openFolder({ path }),
    copyPath: (path) => copyOfDemo(path, S.WHAT_PATH, { path }),
  };

  const submenu = document.querySelector('#recent-projects-menu');
  startRowMenu(document.querySelector('#recent-projects-panel'), '.recent-project-item', (row) => {
    const { path } = row.dataset;
    // The list shows under the mouse, which now goes to the menu beside it.
    const openedByKeys = submenu.classList.contains(SUBMENU_OPEN_CLASS);
    submenu.classList.add(SUBMENU_OPEN_CLASS);
    return {
      label: S.label(fileNameOf(path)),
      items: [
        ...projectFileItems(path, row.classList.contains('missing') && STRINGS.NAV.RECENT_MISSING_TITLE, act),
        { separator: true },
        { label: STRINGS.NAV.RECENT_MISSING_REMOVE, onSelect: () => forget(path) },
      ],
      onClose: () => { if (!openedByKeys) submenu.classList.remove(SUBMENU_OPEN_CLASS); },
    };
  });

  // The File button is the project's name only in the new look (page_shell.js).
  startRowMenu(document.querySelector('.menu-dropdown[data-menu="file"]'), '.menu-dropdown-btn', (button) => {
    const name = button.querySelector('.shell-project-name')?.textContent;
    return name === undefined ? null : { label: S.label(name), items: projectFileItems(currentPath(), false, act) };
  });
}
