// demo_file_menu.js
// The right-click menu of a demo listed outside the queue (#1111): the
// Auditor's lists, the Analyzer's, and the needs-attention window. Each list
// says which demo a row is with `data-demo-path`.

import { copyOfDemo, createDemoFileActions } from './demo_menu_actions.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { fileNameOf, pathKey, shownPath } from './path_display.js';
import { startRowMenu } from './row_menu.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';

const ANALYZER_LIST = '#analyzer-demo-tbody';
const ATTENTION_LIST = '#queue-attention-rows';

const LISTS = [
  ANALYZER_LIST, ATTENTION_LIST,
  '#audit-results-body', '#split-list', '#rename-body', '#repair-body', '#p47-body', '#p47-converted-body',
];

/**
 * The menu's items, top to bottom: open, add, copy.
 * @param {{ queued: boolean, inAnalyzer: boolean }} where  whether the demo is in
 *   the queue, and whether its list is the Analyzer's own, where a click opens it
 * @param {object} act  what each item runs
 */
export function demoFileMenuItems({ queued, inAnalyzer }, act) {
  const S = STRINGS.CONTEXT_MENU;
  const F = STRINGS.DEMO_FILE_MENU;
  return [
    !inAnalyzer && { label: S.OPEN_IN_ANALYZER, onSelect: act.openInAnalyzer },
    { label: F.ADD, onSelect: act.add, disabled: queued && F.ALREADY_ADDED },
    { label: S.OPEN_FOLDER, onSelect: act.openFolder },
    { separator: true },
    { label: S.COPY_NAME, onSelect: act.copyName },
    { label: S.COPY_PATH, onSelect: act.copyPath },
  ];
}

/**
 * Hooks the menu onto the lists.
 * @param {object} app
 *   getDemos() the queue; addDemos(paths) adds demo files to it as
 *   + Add Demo Files does; ensureDemoFiles demo_file_recheck.js's
 *   ensurePresent, asked about a demo that is in the queue
 */
export function startDemoFileMenu({ getDemos, addDemos, ensureDemoFiles }) {
  const S = STRINGS.CONTEXT_MENU;
  const F = STRINGS.DEMO_FILE_MENU;
  const queuedAt = (path) => getDemos().find((demo) => pathKey(demo.path) === pathKey(path));
  async function isThere([demo]) {
    const queued = queuedAt(demo.path);
    return !queued || ensureDemoFiles([queued]);
  }
  const file = createDemoFileActions(isThere);
  // The window would stay over the Analyzer. Still up when the file turns out gone.
  const fromAttention = createDemoFileActions(async (demos) => {
    if (!(await isThere(demos))) return false;
    document.querySelector('#queue-attention-close-btn').click();
    return true;
  });

  function add({ name, path }) {
    logFrontendEvent(F.addLog(path));
    showToast(F.adding(name), 'info');
    // The scan says itself what came of it.
    Promise.resolve(addDemos([path])).catch((err) => console.error('Right-click menu: adding a demo failed:', err));
  }

  function menuOf(row, selector) {
    const path = shownPath(row.dataset.demoPath);
    const demo = { path, name: fileNameOf(path) };
    return {
      label: S.label(demo.name),
      items: demoFileMenuItems({ queued: !!queuedAt(path), inAnalyzer: selector === ANALYZER_LIST }, {
        openInAnalyzer: () => (selector === ATTENTION_LIST ? fromAttention : file).openInAnalyzer(demo),
        add: () => add(demo),
        openFolder: () => file.openFolder(demo),
        copyName: () => copyOfDemo(demo.name, S.WHAT_NAME, demo),
        copyPath: () => copyOfDemo(demo.path, S.WHAT_PATH, demo),
      }),
    };
  }

  for (const selector of LISTS) {
    const list = document.querySelector(selector);
    if (list) startRowMenu(list, '[data-demo-path]', (row) => menuOf(row, selector));
  }
}
