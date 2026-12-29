// copy_text.js
// Puts text on the clipboard for a right-click menu's Copy (#1111), and says so.

import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';

const S = STRINGS.CONTEXT_MENU;

/** Copies `text`; `what` names it in the toast, and `doneLog` is the activity
 *  log's line once it is copied. */
export async function copyText(text, what, doneLog) {
  try {
    await navigator.clipboard.writeText(text);
    showToast(S.copied(what), 'info');
    logFrontendEvent(doneLog);
  } catch (err) {
    console.error('Clipboard write failed:', err);
    showToast(S.COPY_FAILED, 'error');
    logFrontendEvent(S.copyFailedLog(what, err));
  }
}
