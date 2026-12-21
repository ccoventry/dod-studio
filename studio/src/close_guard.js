// close_guard.js
// What stands between the user and losing work when the window closes or the
// page reloads: a running batch (#545), running renders (#1439) or a combine
// (#1496), a protocol-47 convert (#1553), an unsaved project, and a settings
// edit still in a focused field. Kept out of main.js,
// which only wires (#683).

import { getCurrentWindow } from '@tauri-apps/api/window';
import { confirmCloseDuringBatch } from './batch_close_prompt.js';
import { batchSerial } from './batch_serial.js';
import { isCaptureRunning } from './capture_pane.js';
import { confirmCloseDuringRenders } from './render_close_prompt.js';
import { isCombineRunning } from './combine_clips.js';
import { confirmCloseDuringP47 } from './p47_close_prompt.js';

/**
 * Asks the unsaved-changes prompt, with its Close wording, when the open
 * project has changes since its last save. Resolves true when Studio may go
 * on and end: nothing unsaved, Save (the modal's Save button has already
 * written the file) or Don't Save; false on Cancel. The window close and the
 * updater's Download & Install and Restart to apply all ask through it, since
 * the installer and the restart end Studio without a close request (#2206).
 * @param {object} app  needsSavePrompt() and requestUnsavedChangesConfirmation()
 *   from project_session.js.
 */
export async function confirmUnsavedBeforeQuit({ needsSavePrompt, requestUnsavedChangesConfirmation }) {
  if (!needsSavePrompt()) return true;
  return !!(await requestUnsavedChangesConfirmation({ closing: true }));
}

/**
 * @param {object} app  needsSavePrompt() and requestUnsavedChangesConfirmation()
 *   from project_session.js, persistAppSettings() saves the settings file.
 */
export function startCloseGuard({ needsSavePrompt, requestUnsavedChangesConfirmation, persistAppSettings }) {
  // Settings are flushed before the window closes: list_editor.js (Init/Custom
  // Commands, numeric fields) only writes on 'change' (blur/Enter), so closing
  // while a field still has focus would otherwise drop an edit that's already
  // in the in-memory state persistAppSettings() reads (a reproducible
  // data-loss case).
  const appWindow = getCurrentWindow();
  appWindow.onCloseRequested(async (event) => {
    event.preventDefault();
    // A running batch first: closing leaves it unwatched (#545).
    if (!(await confirmCloseDuringBatch({ isRunning: isCaptureRunning, batchId: batchSerial }))) return;
    // Renders and a combine can't go on without Studio: closing stops them
    // (#1439, #1496).
    if (!(await confirmCloseDuringRenders({ isCombining: isCombineRunning }))) return;
    // A protocol-47 Convert or Undo renames the user's demos: it stops after
    // the demo it is on (#1553).
    if (!(await confirmCloseDuringP47())) return;
    // Project state changed since the last save: offer save, discard or cancel.
    if (!(await confirmUnsavedBeforeQuit({ needsSavePrompt, requestUnsavedChangesConfirmation }))) return;
    await persistAppSettings();
    await appWindow.destroy();
  });

  // A page reload (F5, Ctrl+R, any in-place navigation) is a WebView2
  // navigation, not a window close, so onCloseRequested never sees it.
  // beforeunload's dialog is browser-native and can't be styled or given
  // custom text (a web platform rule against sites faking dialogs); setting
  // returnValue is what shows it.
  window.addEventListener('beforeunload', (event) => {
    if (needsSavePrompt()) {
      event.preventDefault();
      event.returnValue = '';
    }
  });
}
