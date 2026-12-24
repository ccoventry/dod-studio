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
import { closingGeneration, setClosing, showToast } from './toast.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

// How long after a rejected destroy the window must still be there to count
// as not closed: well past the 1.5 s a rejected destroy's window was seen to
// take to go (#2012), so a slow teardown never flashes the toast.
const STILL_OPEN_AFTER_DESTROY_MS = 10000;
const CLOSE_FAILED_TOAST_MS = 6000;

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
  let stillOpenTimer = null;
  // Set when a close's settings save failed and Studio stayed open: the next
  // close quits even if its save fails too, so a save that can never work (a
  // read-only settings folder) can't keep Studio from closing. The same rule
  // as a batch that does not stop (batch_close_prompt.js, #1835).
  let saveFailedOnLastClose = false;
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
    if (needsSavePrompt()) {
      const outcome = await requestUnsavedChangesConfirmation({ closing: true });
      if (!outcome) return; // Cancel — leave the window open
      // 'save' already wrote the file inside the modal's Save button
      // handler; 'discard' falls through to close as-is either way.
    }
    // Studio is going now: a call racing the webview's teardown is logged
    // without an error toast (#2012). A save that fails leaves Studio open,
    // so its errors show again.
    clearTimeout(stillOpenTimer);
    setClosing(true);
    const generation = closingGeneration();
    const quitEvenIfUnsaved = saveFailedOnLastClose;
    let saved;
    try {
      saved = await persistAppSettings();
    } catch (err) {
      if (!quitEvenIfUnsaved) {
        saveFailedOnLastClose = true;
        setClosing(false);
        throw err;
      }
      saved = { failed: true, error: err?.message ?? err };
    }
    if (saved?.failed) {
      if (!quitEvenIfUnsaved) {
        // saveSettings' own toast was held back as Studio was closing, so
        // this one says why the save failed and that Studio stayed open.
        saveFailedOnLastClose = true;
        setClosing(false);
        showToast(STRINGS.CLOSE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed(saved.error)), 'error', CLOSE_FAILED_TOAST_MS);
        return;
      }
      logFrontendEvent(STRINGS.CLOSE_SETTINGS_NOT_SAVED_QUIT_LOG(saved.error));
    }
    saveFailedOnLastClose = false;
    try {
      await appWindow.destroy();
    } catch (err) {
      // destroy itself can reject with "failed to send message to the
      // webview" while the window still goes (seen 1.5 s later), so its
      // rejection keeps the flag and is logged as a close-time error.
      // Telling the two apart by outcome, not by the error's text: if this
      // page still runs after the grace period, the window stayed, so the
      // flag clears and the failure shows (#2012). The timer leaves the flag
      // alone if another close, restart or install has set it since.
      clearTimeout(stillOpenTimer);
      stillOpenTimer = setTimeout(() => {
        if (closingGeneration() !== generation) return;
        setClosing(false);
        showToast(STRINGS.CLOSE_FAILED(err?.message ?? err), 'error', CLOSE_FAILED_TOAST_MS);
      }, STILL_OPEN_AFTER_DESTROY_MS);
      throw err;
    }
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
