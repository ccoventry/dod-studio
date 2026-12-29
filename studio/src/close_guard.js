// close_guard.js
// What stands between the user and losing work when Studio ends, whichever way
// it does: a running batch (#545), everything else that runs
// (quit_question.js), an unsaved project, and an edit still in a focused
// field. The window close, an update's install and its restart all go through
// here (#2206). Kept out of main.js, which only wires (#683).

import { getCurrentWindow } from '@tauri-apps/api/window';
import { confirmCloseDuringBatch } from './batch_close_prompt.js';
import { batchSerial } from './batch_serial.js';
import { isBatchHandedOver, isCaptureRunning } from './capture_pane.js';
import { confirmRunningWork, QUIT_WAY } from './quit_question.js';
import { runningWork, saveTyped, setEnding } from './running_work.js';
import { closingGeneration, setClosing, showToast } from './toast.js';
import { drainFrontendLog, logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

// How long after a rejected destroy the window must still be there to count
// as not closed: well past the 1.5 s a rejected destroy's window was seen to
// take to go (#2012), so a slow teardown never flashes the toast.
const STILL_OPEN_AFTER_DESTROY_MS = 10000;
const CLOSE_FAILED_TOAST_MS = 6000;

/**
 * Makes prepareToQuit(way), everything between a press of the updater's Restart
 * to Apply or Download & Install and Studio's end by `way` (QUIT_WAY), which
 * comes without a close request (#2206): the question about work that is
 * running, as closing asks it; then the unsaved-changes prompt with its Close
 * wording (Save has already written the file inside the modal; Don't Save goes
 * on as-is); then the review marks and the settings are saved, and the activity
 * log's queued lines sent, which the end would drop (#2012). It resolves false
 * when the user cancels a question, or the first time the settings save fails
 * (createFinalSettingsSave). With no `way`, for an update about to download,
 * Studio isn't ending yet: it saves the same things and leaves running work
 * out, which goes on through the download. The window close shares the
 * questions and the two saves but runs them itself, already marked as closing
 * (startCloseGuard). A running batch is each caller's own question: the close
 * asks it, the updater's batch guard refuses. The closing flag is the updater's
 * too.
 * @param {object} app  needsSavePrompt() and requestUnsavedChangesConfirmation()
 *   from project_session.js, flushReviewLibrary() writes the review marks
 *   still queued (a rejection is logged and Studio still ends),
 *   persistAppSettings() saves the settings file and answers
 *   { failed, error } (settings_sync.js).
 */
export function createPrepareToQuit({ needsSavePrompt, requestUnsavedChangesConfirmation, flushReviewLibrary, persistAppSettings }) {
  const startFinalSave = createFinalSettingsSave({
    persistAppSettings,
    stayedOpenText: STRINGS.UPDATE_SETTINGS_NOT_SAVED,
    wentOnLog: STRINGS.UPDATE_SETTINGS_NOT_SAVED_LOG,
  });
  return (way = null) => endingUnlessStopped(async () => {
    if (!(await confirmQuit(way, { needsSavePrompt, requestUnsavedChangesConfirmation }))) return false;
    const finalSave = startFinalSave();
    await flushMarks(flushReviewLibrary);
    if (!(await finalSave())) return false;
    await drainFrontendLog();
    return true;
  });
}

/**
 * The settings save before Studio ends, and the rule for one that fails
 * (#2012): Studio stays open and a sticky toast says why and what the next try
 * does; from then on a try goes on even if its save fails too, until one of
 * these saves works (an ordinary settings save in between doesn't count). So
 * a save that can never work (a read-only settings folder) can't keep Studio
 * from ending, the same rule as a batch that does not stop
 * (batch_close_prompt.js, #1835). The rule holds past the next try because one
 * press of Download & Install saves twice, before the download and before the
 * install (#2206).
 * @param {object} options  persistAppSettings() as createPrepareToQuit takes
 *   it; stayedOpenText(saveFailed) and wentOnLog(error) are the toast and the
 *   activity-log line for this way of ending Studio; onStayOpen() runs just
 *   before that toast.
 * @returns {() => () => Promise<boolean>} call it as Studio's end starts: it
 *   takes the last toast down and returns the save, which resolves false when
 *   Studio must stay open.
 */
function createFinalSettingsSave({ persistAppSettings, stayedOpenText, wentOnLog, onStayOpen = () => {} }) {
  let toldNotSaved = false;
  let notSavedToast = null;
  return () => {
    notSavedToast?.remove();
    notSavedToast = null;
    const goOnUnsaved = toldNotSaved;
    return async () => {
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
      // batch's stay-open toast is (#1835): it says what the next try does.
      onStayOpen();
      notSavedToast = showToast(stayedOpenText(STRINGS.IPC.settingsSaveFailed(saved.error)), 'error', 0, { sticky: true }) ?? null;
      return false;
    };
  };
}

/** A batch the game or the backend has: closing leaves it unwatched (#545). */
const isBatchRunning = () => isCaptureRunning() || isBatchHandedOver();

// The presses whose steps still run: the title bar's X can be clicked again.
const pressesUnderWay = new Set();

/** Runs `steps`, which resolve whether Studio may end; when it stays open, new
 *  work may start again. Not while another press still goes on: a second one is
 *  answered no under the first one's question, and takes the place of its
 *  unsaved-changes prompt, which answers the first no. */
async function endingUnlessStopped(steps) {
  let go = false;
  pressesUnderWay.add(steps);
  try {
    go = await steps();
    return go;
  } finally {
    pressesUnderWay.delete(steps);
    if (!go && pressesUnderWay.size === 0) setEnding(false);
  }
}

/** The questions before Studio ends by `way`, or with none before a download
 *  (createPrepareToQuit). Resolves false when the user cancels one. */
async function confirmQuit(way, { needsSavePrompt, requestUnsavedChangesConfirmation }) {
  // First, so an edit in a focused field counts as unsaved below.
  await saveTyped();
  if (way && !(await confirmRunningWork(way))) return false;
  // Project state changed since the last save, by the work just stopped too:
  // offer save, discard or cancel. 'save' already wrote the file inside the
  // modal's Save button handler; 'discard' goes on as-is either way.
  return !needsSavePrompt() || !!(await requestUnsavedChangesConfirmation({ closing: true }));
}

/** Writes the queued review marks before Studio ends. On its own: a flush that
 *  fails must not stop the settings save or the close, or leave the closing
 *  flag on with Studio open, and the close's toast is about the settings, so
 *  it isn't the save's try either. */
async function flushMarks(flushReviewLibrary) {
  try {
    await flushReviewLibrary();
  } catch (err) {
    logFrontendEvent(STRINGS.CLOSE_REVIEW_FLUSH_FAILED_LOG(err?.message ?? String(err), err?.stack ?? STRINGS.ERROR_REPORTER.NO_STACK));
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
  const appWindow = getCurrentWindow();
  let stillOpenTimer = null;
  const startFinalSave = createFinalSettingsSave({
    persistAppSettings,
    stayedOpenText: STRINGS.CLOSE_SETTINGS_NOT_SAVED,
    wentOnLog: STRINGS.CLOSE_SETTINGS_NOT_SAVED_QUIT_LOG,
    onStayOpen: () => stayedOpen(),
  });
  const stayedOpen = () => {
    setClosing(false);
    setEnding(false);
  };
  appWindow.onCloseRequested(async (event) => {
    event.preventDefault();
    // A running batch first: closing leaves it unwatched (#545).
    if (!(await confirmCloseDuringBatch({ isRunning: isBatchRunning, batchId: batchSerial }))) return;
    if (!(await endingUnlessStopped(() => confirmQuit(QUIT_WAY.CLOSE, { needsSavePrompt, requestUnsavedChangesConfirmation })))) return;
    // Studio is going now: a call racing the webview's teardown is logged
    // without an error toast (#2012). A save that fails leaves Studio open,
    // so its errors show again.
    clearTimeout(stillOpenTimer);
    const finalSave = startFinalSave();
    setClosing(true);
    const generation = closingGeneration();
    await flushMarks(flushReviewLibrary);
    if (!(await finalSave())) return;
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
      // flag clears and the failure shows (#2012). The timer leaves the flag
      // alone if another close, restart or install has set it since.
      clearTimeout(stillOpenTimer);
      stillOpenTimer = setTimeout(() => {
        if (closingGeneration() !== generation) return;
        stayedOpen();
        showToast(STRINGS.CLOSE_FAILED(err?.message ?? err), 'error', CLOSE_FAILED_TOAST_MS);
      }, STILL_OPEN_AFTER_DESTROY_MS);
      throw err;
    }
  });

  // A page reload (F5, Ctrl+R, any in-place navigation) is a WebView2
  // navigation, not a window close, so onCloseRequested never sees it.
  // beforeunload's dialog is browser-native and can't be styled or given
  // custom text (a web platform rule against sites faking dialogs); setting
  // returnValue is what shows it. Work the backend goes on with counts too: the
  // new page would never hear how it ended.
  window.addEventListener('beforeunload', (event) => {
    if (needsSavePrompt() || isBatchRunning() || runningWork().length > 0) {
      event.preventDefault();
      event.returnValue = '';
    }
  });
}
