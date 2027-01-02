// close_guard.js
// What stands between the user and losing work when the window closes or the
// page reloads: a running batch (#545), running renders (#1439) or a combine
// (#1496), a protocol-47 convert (#1553), an unsaved project, review marks that
// can't be saved (#2439), and a settings edit still in a focused field. Kept out of main.js,
// which only wires (#683).

import { getCurrentWindow } from '@tauri-apps/api/window';
import { confirmCloseDuringBatch } from './batch_close_prompt.js';
import { batchSerial } from './batch_serial.js';
import { projectLeft } from './batch_marks.js';
import { isCaptureCancelled, isCaptureRunning } from './capture_pane.js';
import { confirmCloseDuringRenders } from './render_close_prompt.js';
import { isCombineRunning } from './combine_clips.js';
import { confirmCloseDuringP47 } from './p47_close_prompt.js';
import { closingGeneration, setClosing, showToast } from './toast.js';
import { drainFrontendLog, logFrontendEvent, stopTakingOpenFiles, takeOpenFilesAgain } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

// How long after a rejected destroy the window must still be there to count
// as not closed: well past the 1.5 s a rejected destroy's window was seen to
// take to go (#2012), so a slow teardown never flashes the toast.
const STILL_OPEN_AFTER_DESTROY_MS = 10000;
const CLOSE_FAILED_TOAST_MS = 6000;

/**
 * Makes prepareToQuit, everything between a press of the updater's Restart to
 * Apply or Download & Install and Studio's end, which comes without a close
 * request (#2206): running renders or a combine, then a protocol-47 convert,
 * asked about as closing asks; then the unsaved-changes prompt with its Close
 * wording (Save has already written the file inside the modal; Don't Save goes
 * on as-is); then the review marks and a settings edit still in a focused field
 * are saved, and the activity log's queued lines sent, which the end would
 * drop (#2012). It resolves false when the user cancels a question, or when one
 * of the two saves keeps Studio open (createFinalSaves). The window
 * close shares the questions and the two saves but runs them itself, already
 * marked as closing (startCloseGuard). A running batch is each caller's own
 * question: the close asks it, the updater's batch guard refuses. The closing
 * flag is the updater's too.
 * @param {object} app  needsSavePrompt() and requestUnsavedChangesConfirmation()
 *   from project_session.js, flushReviewLibrary() writes the review marks
 *   still queued, asks when it can't, and resolves false when the user keeps
 *   Studio open (a rejection is logged and Studio still ends),
 *   persistAppSettings() saves the settings file and answers
 *   { failed, error } (settings_sync.js).
 */
export function createPrepareToQuit({ needsSavePrompt, requestUnsavedChangesConfirmation, flushReviewLibrary, persistAppSettings }) {
  const startFinalSaves = createFinalSaves({
    flushReviewLibrary,
    persistAppSettings,
    stayedOpenText: STRINGS.UPDATE_SETTINGS_NOT_SAVED,
    wentOnLog: STRINGS.UPDATE_SETTINGS_NOT_SAVED_LOG,
  });
  return async function prepareToQuit() {
    if (!(await confirmQuit({ needsSavePrompt, requestUnsavedChangesConfirmation, forUpdate: true }))) return false;
    const finalSaves = startFinalSaves();
    if (!(await finalSaves())) return false;
    await drainFrontendLog();
    return true;
  };
}

/**
 * The two saves before Studio ends: the review marks still queued, then the
 * settings. Marks that can't be written are asked about (#2439): when the user
 * keeps Studio open over them, the settings aren't tried. A settings save that
 * fails keeps Studio open too, with a sticky toast that says why and what the
 * next try does (#2012); from then on a try goes on even if its save fails
 * again, until one of these saves works or the user keeps Studio open over
 * the marks (an ordinary settings save in between doesn't count). So a save
 * that can never work (a read-only settings folder) can't keep Studio from
 * ending, the same rule as a batch that does not stop (batch_close_prompt.js,
 * #1835).
 * @param {object} options  flushReviewLibrary() and persistAppSettings() as
 *   createPrepareToQuit takes them; stayedOpenText(saveFailed) and
 *   wentOnLog(error) are the toast and the activity-log line for this way of
 *   ending Studio; onStayOpen() runs when Studio stays open, before that toast.
 * @returns {() => () => Promise<boolean>} call it as Studio's end starts: it
 *   takes the last toast down and returns the saves, which resolve false when
 *   Studio must stay open.
 */
function createFinalSaves({ flushReviewLibrary, persistAppSettings, stayedOpenText, wentOnLog, onStayOpen = () => {} }) {
  let toldNotSaved = false;
  let notSavedToast = null;
  return () => {
    notSavedToast?.remove();
    notSavedToast = null;
    const goOnUnsaved = toldNotSaved;
    return async () => {
      if (!(await flushMarks(flushReviewLibrary))) {
        // The settings weren't tried this time, so the next try that can't
        // save them says so again rather than going on without them.
        toldNotSaved = false;
        onStayOpen();
        return false;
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
      toldNotSaved = !!saved?.failed;
      if (!saved?.failed) return true;
      if (goOnUnsaved) {
        logFrontendEvent(wentOnLog(saved.error));
        return true;
      }
      // Says why the save failed itself: saveSettings' own toast is held back
      // while Studio is closing, and gone in seconds otherwise. Sticky, as the
      // batch's stay-open toast is (#1835): it says what the next try does. A
      // second try's isn't shown again, so the first one's stays the one to
      // take down.
      onStayOpen();
      notSavedToast = showToast(stayedOpenText(STRINGS.IPC.settingsSaveFailed(saved.error)), 'error', 0, { sticky: true }) ?? notSavedToast;
      return false;
    };
  };
}

/** prepareToQuit's questions, which the window close asks too: it saves after
 *  them itself, already marked as closing (#2012). `forUpdate`: an update asks.
 *  Resolves false when the user cancels one. */
async function confirmQuit({ needsSavePrompt, requestUnsavedChangesConfirmation, forUpdate = false }) {
  // Renders and a combine can't go on without Studio: ending it stops them
  // (#1439, #1496).
  if (!(await confirmCloseDuringRenders({ isCombining: isCombineRunning, forUpdate }))) return false;
  // A protocol-47 Convert or Undo renames the user's demos: it stops after
  // the demo it is on (#1553).
  if (!(await confirmCloseDuringP47())) return false;
  // Project state changed since the last save: offer save, discard or cancel.
  // 'save' already wrote the file inside the modal's Save button handler;
  // 'discard' goes on as-is either way.
  return !needsSavePrompt() || !!(await requestUnsavedChangesConfirmation({ closing: true }));
}

/** Writes the queued review marks before Studio ends. Resolves false when they
 *  can't be written and the user keeps Studio open. On its own: a flush that
 *  fails must not stop the settings save or the close, or leave the closing
 *  flag on with Studio open, and the toast is about the settings, so it isn't
 *  the save's try either. */
async function flushMarks(flushReviewLibrary) {
  try {
    return (await flushReviewLibrary()) !== false;
  } catch (err) {
    logFrontendEvent(STRINGS.CLOSE_REVIEW_FLUSH_FAILED_LOG(err?.message ?? String(err), err?.stack ?? STRINGS.ERROR_REPORTER.NO_STACK));
    return true;
  }
}

/**
 * @param {object} app  as createPrepareToQuit takes it.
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
  const startFinalSaves = createFinalSaves({
    flushReviewLibrary,
    persistAppSettings,
    stayedOpenText: STRINGS.CLOSE_SETTINGS_NOT_SAVED,
    wentOnLog: STRINGS.CLOSE_SETTINGS_NOT_SAVED_QUIT_LOG,
    onStayOpen: () => {
      setClosing(false);
      takeOpenFilesAgain();
    },
  });
  appWindow.onCloseRequested(async (event) => {
    event.preventDefault();
    // A running batch first: closing leaves it unwatched (#545).
    if (!(await confirmCloseDuringBatch({ isRunning: isCaptureRunning, isCancelled: isCaptureCancelled, batchId: batchSerial }))) return;
    if (!(await confirmQuit({ needsSavePrompt, requestUnsavedChangesConfirmation }))) return;
    // Studio is going now: a call racing the webview's teardown is logged
    // without an error toast (#2012). A save that fails leaves Studio open,
    // so its errors show again.
    clearTimeout(stillOpenTimer);
    const finalSaves = startFinalSaves();
    setClosing(true);
    const generation = closingGeneration();
    // A file opened from Explorer from here on opens in a new window, not in
    // this one while it saves and goes (#2080).
    await stopTakingOpenFiles();
    if (!(await finalSaves())) return;
    // Nothing keeps Studio open any more: marks the user chose not to save
    // are given up now, and not at the answer, which a failed save can follow.
    await projectLeft();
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
