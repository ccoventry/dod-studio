// demo_context_menu.js
// The right-click menu on a Master Demo Queue row (#1111). Every item runs
// the function an existing button or menu already runs (Launch Preview, the
// row's own Split / Locate / Remove buttons, Review, Open in Demo Analyzer,
// Reveal in Explorer); only the two copies are new, and they are one-line
// clipboard writes. It acts on the clicked row alone, however many are ticked.

import { createContextMenu } from './context_menu.js';
import { setDemoRowMenuHandler } from './master_pane.js';
import { revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import { openAnalyzerDemo } from './analyzer_pane.js';
import { switchNavTab } from './nav.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { demoMenuItems } from './demo_menu_items.js';
import { splitBlockedReason } from './queue_multimap.js';

/** What clicking the row's own button for an action does, or null when the row has none. */
function rowButton(row, selector) {
  const btn = row.querySelector(selector);
  return btn ? () => btn.click() : null;
}

async function copyText(text, what, demo) {
  try {
    await navigator.clipboard.writeText(text);
    showToast(STRINGS.CONTEXT_MENU.copied(what), 'info');
    logFrontendEvent(STRINGS.CONTEXT_MENU.copiedLog(what, demo.name || demo.path));
  } catch (err) {
    console.error('Clipboard write failed:', err);
    showToast(STRINGS.CONTEXT_MENU.COPY_FAILED, 'error');
    logFrontendEvent(STRINGS.CONTEXT_MENU.copyFailedLog(what, err));
  }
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
  const whenPresent = (demo, run) => () => ensureDemoFiles([demo]).then((ok) => { if (ok) run(); });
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
      openInAnalyzer: whenPresent(demo, () => { switchNavTab('demo-analyzer'); openAnalyzerDemo(demo.path); }),
      openFolder: whenPresent(demo, () => {
        logFrontendEvent(STRINGS.CONTEXT_MENU.openFolderLog(demo.path));
        revealInExplorer(demo.path).catch(() => {}); // revealInExplorer already toasts and logs the failure
      }),
      split: rowButton(row, '.multimap-split-btn'),
      splitBlocked: splitBlockedReason(row),
      useFound: rowButton(row, '.use-found-copy-btn'),
      locate: rowButton(row, '.locate-demo-btn'),
      lookAgain: rowButton(row, '.look-again-row-btn'),
      lookBlocked: row.querySelector('.look-again-row-btn')?.disabled ? STRINGS.MISSING_DEMOS.LOOK_BLOCKED : false,
      groupHalf: groups.group,
      ungroupHalf: groups.ungroup,
      copyName: () => copyText(demo.name || '', STRINGS.CONTEXT_MENU.WHAT_NAME, demo),
      copyPath: () => copyText(demo.path, STRINGS.CONTEXT_MENU.WHAT_PATH, demo),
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
