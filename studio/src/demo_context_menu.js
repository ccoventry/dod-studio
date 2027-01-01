// demo_context_menu.js
// The right-click menu on a Master Demo Queue row (#1111). Every item runs
// the function an existing button or menu already runs (Launch Preview, the
// row's own Split / Locate / Remove buttons, Review, Open in Demo Analyzer,
// Reveal in Explorer) or, for its file and the two copies, demo_menu_actions.js's.
// It acts on the clicked row alone, however many are ticked.

import { createContextMenu } from './context_menu.js';
import { setDemoRowMenuHandler } from './master_pane.js';
import { copyOfDemo, createDemoFileActions } from './demo_menu_actions.js';
import { STRINGS } from './strings.js';
import { demoMenuItems } from './demo_menu_items.js';
import { splitBlockedReason } from './queue_multimap.js';

/** What clicking the row's own button for an action does, or null when the row has none. */
function rowButton(row, selector) {
  const btn = row.querySelector(selector);
  return btn ? () => btn.click() : null;
}

/**
 * Hooks the menu onto the queue's rows.
 * @param {object} app
 * @param {Function} app.startReview  review_mode.js's startReview(paths, opts)
 * @param {Function} app.ensureDemoFiles  demo_file_recheck.js's ensurePresent:
 *   Open in Demo Analyzer and Open Folder look at the file first (Preview and
 *   Review look through their own paths)
 * @param {Function} app.demoGroupActions  demo_groups.js's menuActions(demo):
 *   `{ group, ungroup }`, each a function or null (#1646)
 */
export function startDemoContextMenu({
  startReview, ensureDemoFiles = async () => true, demoGroupActions = () => ({ group: null, ungroup: null }),
}) {
  const file = createDemoFileActions(ensureDemoFiles);
  const menu = createContextMenu();
  setDemoRowMenuHandler(({ demo, row, select, at, fromKeyboard }) => {
    const groups = demoGroupActions(demo);
    const actions = {
      // Preview and Review work on the demo open in Highlight Details, so the
      // row is selected first, exactly as a left click would.
      launchPreview: () => { if (select()) document.querySelector('#btn-launch-preview')?.click(); },
      review: () => startReview([demo.path], {
        covers: document.querySelector('#review-covers-select')?.value,
      }),
      openInAnalyzer: () => file.openInAnalyzer(demo),
      openFolder: () => file.openFolder(demo),
      split: rowButton(row, '.multimap-split-btn'),
      splitBlocked: splitBlockedReason(row),
      useFound: rowButton(row, '.use-found-copy-btn'),
      locate: rowButton(row, '.locate-demo-btn'),
      lookAgain: rowButton(row, '.look-again-row-btn'),
      lookBlocked: row.querySelector('.look-again-row-btn')?.disabled ? STRINGS.MISSING_DEMOS.LOOK_BLOCKED : false,
      groupHalf: groups.group,
      ungroupHalf: groups.ungroup,
      copyName: () => copyOfDemo(demo.name || '', STRINGS.CONTEXT_MENU.WHAT_NAME, demo),
      copyPath: () => copyOfDemo(demo.path, STRINGS.CONTEXT_MENU.WHAT_PATH, demo),
      remove: rowButton(row, '.list-editor-remove-btn'),
    };
    row.classList.add('context-target');
    menu.open({
      at,
      items: demoMenuItems(demo, actions),
      label: STRINGS.CONTEXT_MENU.label(demo.name || demo.path),
      focusFirst: fromKeyboard,
      onClose: () => row.classList.remove('context-target'),
    });
  });
}
