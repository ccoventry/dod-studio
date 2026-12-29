// project_menus.js
// The right-click menus of a project's file (#1111): a line of File → Open
// Recent, and the project's name at the top of the new look's sidebar.

import { CLOSE_MENU_EVENT, SUBMENU_OPEN_CLASS } from './app_menu.js';
import { copyOfDemo, createDemoFileActions } from './demo_menu_actions.js';
import { filesExist, logFrontendEvent } from './ipc_bridge.js';
import { fileNameOf } from './path_display.js';
import { startRowMenu } from './row_menu.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';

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

/** Whether the project file at `path` is still there, with a toast when it isn't. */
async function isThere([{ path }]) {
  const found = await filesExist([path]);
  if (found?.[0] !== false) return true;
  showToast(STRINGS.NAV.projectGone(path), 'error');
  return false;
}

/** The menu of the lines of File → Open Recent. */
function startRecentMenu(forget, act) {
  const S = STRINGS.CONTEXT_MENU;
  const panel = document.querySelector('#recent-projects-panel');
  const submenu = document.querySelector('#recent-projects-menu');
  const fileMenu = submenu.closest('.menu-dropdown');
  const isListOpen = () => fileMenu.classList.contains('open') && submenu.classList.contains(SUBMENU_OPEN_CLASS);

  // File closes with a pick, by key as by mouse, and gives the focus back.
  const picked = (run) => () => {
    document.dispatchEvent(new Event(CLOSE_MENU_EVENT));
    run();
  };
  const menu = startRowMenu(panel, '.recent-project-item', (row) => {
    const { path } = row.dataset;
    // The list shows under the mouse, which now goes to the menu beside it.
    submenu.classList.add(SUBMENU_OPEN_CLASS);
    // It goes with its list: the mouse on another item of File, or on Help, shuts that.
    const watch = new MutationObserver(() => { if (!isListOpen()) menu.close({ restoreFocus: false }); });
    [fileMenu, submenu].forEach((node) => watch.observe(node, { attributeFilter: ['class'] }));
    const items = [
      ...projectFileItems(path, row.classList.contains('missing') && STRINGS.NAV.RECENT_MISSING_TITLE, act),
      { separator: true },
      {
        label: STRINGS.NAV.RECENT_REMOVE,
        onSelect() {
          logFrontendEvent(STRINGS.NAV.recentRemovedLog(path));
          forget(path);
        },
      },
    ];
    return {
      label: S.label(fileNameOf(path)),
      items: items.map((item) => (item.separator ? item : { ...item, onSelect: picked(item.onSelect) })),
      onClose() {
        watch.disconnect();
        // The missing-file check may have drawn the list again under the menu.
        if (!row.isConnected && document.activeElement === document.body) {
          [...panel.querySelectorAll('.recent-project-item')].find((line) => line.dataset.path === path)?.focus();
        }
        // With the focus back on a line the keys go on in the list, so it stays theirs.
        if (!submenu.contains(document.activeElement)) submenu.classList.remove(SUBMENU_OPEN_CLASS);
      },
    };
  });
}

/**
 * @param {object} app  forget(path) recent_projects.js's, which takes a line
 *   off Open Recent, and currentPath() the open project's file, or null
 */
export function startProjectMenus({ forget, currentPath }) {
  const S = STRINGS.CONTEXT_MENU;
  const file = createDemoFileActions(isThere);
  const act = {
    openFolder: (path) => file.openFolder({ path }),
    copyPath: (path) => copyOfDemo(path, S.WHAT_PATH, { path }),
  };
  startRecentMenu(forget, act);

  // The File button is the project's name only in the new look (page_shell.js).
  startRowMenu(document.querySelector('.menu-dropdown[data-menu="file"]'), '.menu-dropdown-btn', (button) => {
    const name = button.querySelector('.shell-project-name')?.textContent;
    return name === undefined ? null : { label: S.label(name), items: projectFileItems(currentPath(), false, act) };
  });
}
