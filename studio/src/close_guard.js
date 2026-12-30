// close_guard.js
// What stands between the user and losing work when the window closes or the
// page reloads: a running batch (#545), running renders (#1439) or a combine
// (#1496), a protocol-47 convert (#1553), a demo backup (#1331), an unsaved
// project, review marks that can't be saved (#2439), and a settings edit still
// in a focused field. Kept out of main.js, which only wires (#683).

import { getCurrentWindow } from '@tauri-apps/api/window';
import { confirmCloseDuringBatch } from './batch_close_prompt.js';
import { batchSerial } from './batch_serial.js';
import { isCaptureRunning } from './capture_pane.js';
import { confirmCloseDuringRenders } from './render_close_prompt.js';
import { isCombineRunning } from './combine_clips.js';
import { confirmCloseDuringP47 } from './p47_close_prompt.js';
import { confirmCloseDuringBackup } from './backup_close_prompt.js';
import { closingGeneration, setClosing, showToast } from './toast.js';
import { drainFrontendLog, logFrontendEvent, stopTakingOpenFiles, takeOpenFilesAgain } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

// How long after a rejected destroy the window must still be there to count
// as not closed: well past the 1.5 s a rejected destroy's window was seen to
// take to go (#2012), so a slow teardown never flashes the toast.
const STILL_OPEN_AFTER_DESTROY_MS = 10000;
const CLOSE_FAILED_TOAST_MS = 6000;

/**
 * @param {object} app  needsSavePrompt() and requestUnsavedChangesConfirmation()
 *   from project_session.js, flushReviewLibrary() writes the review marks
 *   still queued, asks when it can't, and resolves false when the user keeps
 *   Studio open (a rejection is logged and the close goes on),
 *   persistAppSettings() saves the settings file and answers
 *   { failed, error } (settings_sync.js).
 */
export function startCloseGuard({ needsSavePrompt, requestUnsavedChangesConfirmation, flushReviewLibrary, persistAppSettings }) {
  // A wrapper that dropped the save's answer kept Studio closing on a failed
  // save in the real app (#2012), so both are passed as they are.
  if (typeof flushReviewLibrary !== 'function') throw new Error('startCloseGuard needs flushReviewLibrary');
  if (typeof persistAppSettings !== 'function') throw new Error('startCloseGuard needs persistAppSettings');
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
  // The sticky toast that said so, taken down when the next close starts.
  let notSavedToast = null;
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
    // A backup of demos stops, its finished copies kept (#1331).
    if (!(await confirmCloseDuringBackup())) return;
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
    notSavedToast?.remove();
    notSavedToast = null;
    setClosing(true);
    const generation = closingGeneration();
    const quitEvenIfUnsaved = saveFailedOnLastClose;
    // A file opened from Explorer from here on opens in a new window, not in
    // this one while it saves and goes (#2080).
    await stopTakingOpenFiles();
    // On its own: a flush that fails must not stop the settings save or the
    // close, or leave the closing flag on with Studio open, and the toast
    // below is about the settings, so it isn't the save's try either.
    try {
      if ((await flushReviewLibrary()) === false) {
        // The settings weren't tried this time, so the next close that can't
        // save them says so again rather than quitting without them.
        saveFailedOnLastClose = false;
        setClosing(false);
        takeOpenFilesAgain();
        return;
      }
    } catch (err) {
      logFrontendEvent(STRINGS.CLOSE_REVIEW_FLUSH_FAILED_LOG(err?.message ?? String(err), err?.stack ?? STRINGS.ERROR_REPORTER.NO_STACK));
    }
    let saved;
    try {
      saved = await persistAppSettings();
    } catch (err) {
      // A save that throws (a field read before its try) is a failed save
      // too: the same toast, and the error with its stack in the log.
      logFrontendEvent(STRINGS.CLOSE_SETTINGS_SAVE_THREW_LOG(err?.message ?? String(err), err?.stack ?? STRINGS.ERROR_REPORTER.NO_STACK));
      saved = { failed: true, error: err?.message ?? err };
    }
    if (saved?.failed) {
      if (!quitEvenIfUnsaved) {
        // saveSettings' own toast was held back as Studio was closing, so
        // this one says why the save failed and that Studio stayed open.
        // Sticky, as the batch's stay-open toast is (#1835): it says what
        // the next close does. A second close's isn't shown again, so the
        // first one's stays the one to take down.
        saveFailedOnLastClose = true;
        setClosing(false);
        takeOpenFilesAgain();
        notSavedToast = showToast(STRINGS.CLOSE_SETTINGS_NOT_SAVED(STRINGS.IPC.settingsSaveFailed(saved.error)), 'error', 0, { sticky: true }) ?? notSavedToast;
        return;
      }
      logFrontendEvent(STRINGS.CLOSE_SETTINGS_NOT_SAVED_QUIT_LOG(saved.error));
    }
    saveFailedOnLastClose = false;
    // The activity log's lines go one at a time, so the close's last ones
    // (a held-back toast, "Closed without saving the settings") are still
    // queued here: destroying the window now would drop them (#2012).
    await drainFrontendLog();
    try {
      await appWindow.destroy();
    } catch (err) {
      // destroy itself can reject with "failed to send message to the
      // webview" while the window still goes (seen 1.5 s later), so its
      // rejection keeps the flag and is logged as a close-time error.
      // Telling the two apart by outcome, not by the error's text: if this
      // page still runs after the grace period, the window stayed, so the
      // flags clear and the failure shows (#2012). The timer leaves the flag
      // alone if another close, restart or install has set it since.
      clearTimeout(stillOpenTimer);
      stillOpenTimer = setTimeout(() => {
        if (closingGeneration() !== generation) return;
        setClosing(false);
        takeOpenFilesAgain();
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
