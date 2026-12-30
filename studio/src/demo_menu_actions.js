// demo_menu_actions.js
// What a right-click menu does with a demo's file, wherever one is shown: on its
// row in the queue (demo_context_menu.js), on another page, on its highlights.

import { openAnalyzerDemo } from './analyzer_pane.js';
import { logFrontendEvent, revealInExplorer } from './ipc_bridge.js';
import { switchNavTab } from './nav.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CONTEXT_MENU;

/** Copies `text`, which is the `what` of `demo`, and says so in a toast and the log. */
export async function copyOfDemo(text, what, demo) {
  try {
    await navigator.clipboard.writeText(text);
    showToast(S.copied(what), 'info');
    logFrontendEvent(S.copiedLog(what, demo.name || demo.path));
  } catch (err) {
    console.error('Clipboard write failed:', err);
    showToast(S.COPY_FAILED, 'error');
    logFrontendEvent(S.copyFailedLog(what, err));
  }
}

/**
 * The two that need the demo's file. Each looks for it first, so one that has gone is
 * said to be missing.
 * @param {(demos) => Promise<boolean>} ensureDemoFiles  demo_file_recheck.js's ensurePresent
 */
export function createDemoFileActions(ensureDemoFiles) {
  const whenPresent = (run) => async (demo) => { if (await ensureDemoFiles([demo])) run(demo); };
  return {
    openInAnalyzer: whenPresent((demo) => {
      switchNavTab('demo-analyzer');
      openAnalyzerDemo(demo.path);
    }),
    openFolder: whenPresent((demo) => {
      logFrontendEvent(S.openFolderLog(demo.path));
      revealInExplorer(demo.path).catch(() => {}); // it already toasts and logs the failure
    }),
  };
}
