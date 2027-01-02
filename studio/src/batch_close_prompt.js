// batch_close_prompt.js
// Asks before DoD Studio closes while a capture batch is running (#545,
// part 1). The game keeps capturing without Studio -- the schedule is already
// in the patched demos, or the hook runs it -- but nothing checks the takes
// at the end until Studio next opens. A local `tauri dev` build starts the game
// outside cargo's job object, so it survives that Studio closing too
// (`native::sys::launcher`, #545 part 4).
//
// The game only keeps capturing once the batch's start has reached it: after
// Start, Studio launches the game, waits for the hook's pipe and sends the
// start about 5 s later. Closed before that, the game would sit at its main
// menu. So a close in that window waits for the start first (bounded), and if
// it never gets there, says the batch has not started and cancels it. If the
// cancel is refused, or the batch is still running 15 s later, Studio stays
// open and says so; a second close of that same batch quits anyway (#1835).
//
// A batch running in the game can also be cancelled from the question, in one
// click, through that same cancel (#1981), and Studio closes once the take
// check has marked the clips it captured. An OBS batch is never left running:
// Studio starts and stops OBS for each clip, so without it nothing records and
// the game ends the batch, and its close only offers the cancel.

import { themedConfirm, dismissThemedConfirm, setThemedConfirmMessage } from './themed_confirm.js';
import { waitForBatchStart, cancelCaptureBatch, logFrontendEvent } from './ipc_bridge.js';
import { whenBatchSettled } from './batch_serial.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** How long a close waits for the batch's start to reach the game. The
 *  pipe opens early in the game's start-up, so this clears a slow one. */
export const START_WAIT_MS = 30000;
/** How long a close waits for a cancelled batch to stop. */
export const CANCEL_WAIT_MS = 15000;

/** Whether a start state from `waitForStart` means the game runs the batch
 *  without Studio. */
function batchRunsWithoutStudio(state) {
  return state === 'sent' || state === 'not_needed';
}

const KEPT_OPEN = Symbol('kept open');

/** The answers to the question about a batch running in the game (#1981). */
const CHOICE = Object.freeze({ CANCEL_AND_CLOSE: 'cancel_and_close', CLOSE: 'close' });

/**
 * Shows a wait in the themed dialog while `work` runs, counting down from
 * `ms`. Resolves to `work`'s result, or `KEPT_OPEN` when the user picks Keep
 * Studio open first (only offered with `canKeepOpen`).
 */
async function whileWaiting(work, { ms, message, canKeepOpen }) {
  const s = STRINGS.BATCH_CLOSE_MODAL;
  const began = Date.now();
  const text = () => (typeof message === 'function'
    ? message(Math.max(0, Math.ceil((ms - (Date.now() - began)) / 1000)))
    : message);
  const clicked = themedConfirm(text(), {
    title: s.WAIT_TITLE,
    cancelLabel: s.KEEP_OPEN_BUTTON,
    hideConfirm: true,
    hideCancel: !canKeepOpen,
  }).then(() => KEPT_OPEN);
  const tick = setInterval(() => setThemedConfirmMessage(text()), 1000);
  try {
    return await Promise.race([clicked, work()]);
  } finally {
    clearInterval(tick);
    dismissThemedConfirm(false);
  }
}

/** Resolves once `isRunning()` is false, or after `ms`. */
async function untilStopped(isRunning, ms) {
  const began = Date.now();
  while (isRunning() && Date.now() - began < ms) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

/**
 * Whether the window may close. True at once when no batch is running;
 * otherwise asks, and only "Close, keep capturing" (offered once the batch
 * runs in the game, not in OBS mode) or "Cancel batch and close" once the
 * batch has stopped says yes. When the cancel is refused or the batch is
 * still running after `CANCEL_WAIT_MS` the answer is no with a sticky error
 * toast, and the next close of that same batch answers yes without a
 * question (#1835). When that batch stops by itself the offer and the toast
 * go.
 *
 * `isCancelled()` says that Cancel Batch was pressed on it: its game is still
 * closing, so the close waits for that and asks nothing.
 *
 * `batchId()` names the running batch (batch_serial's batchSerial); a
 * failed cancel only lets that batch's next close through.
 *
 * `waitForStart(ms)` resolves to where the batch's start stands once it is
 * no longer on its way to the game, or `ms` has passed (ipc_bridge's
 * waitForBatchStart). `cancelBatch()` asks the running batch to stop.
 * `whenSettled(id, ms)` resolves once batch `id`'s take check has marked its
 * clips, or after `ms` (batch_serial's whenBatchSettled).
 *
 * A second close while the first still asks or waits (the title bar's X
 * clicked again) answers no at once and opens nothing: the dialog is one
 * element, and a second one over it took the first's answer, so the end of
 * one wait dismissed the other's question and Studio stayed open.
 */
export async function confirmCloseDuringBatch(args) {
  if (!args.isRunning()) {
    forgetFailedCancel();
    return true;
  }
  if (asking) return false;
  // The last close of this very batch could not stop it and Studio stayed open
  // to say so; closing again means the user accepts leaving it (#1835). A
  // different batch is a new question.
  const batch = args.batchId();
  if (failedBatch !== null && failedBatch === batch) {
    forgetFailedCancel();
    logFrontendEvent(STRINGS.BATCH_CLOSE_MODAL.CLOSED_AFTER_FAILED_CANCEL_LOG);
    return true;
  }
  forgetFailedCancel();
  asking = true;
  try {
    return await askBeforeClose({
      ...args,
      batch,
      onCancelFailed: (toast) => armSecondClose(batch, args.isRunning, toast),
    });
  } finally {
    asking = false;
  }
}

let asking = false;
/** The batch (`batchId()`) whose cancel the last close could not finish, or
 *  null. */
let failedBatch = null;
/** The sticky toast of that failed cancel, and the poll that watches for the
 *  batch to stop. */
let failedToast = null;
let failedWatch = null;

/** Ms between looks at whether a batch with a failed cancel has stopped. */
const STOP_WATCH_MS = 500;

/** The next close of `batch` quits; once the batch stops by itself the quit
 *  offer and its toast go (#1835). */
function armSecondClose(batch, isRunning, toast) {
  forgetFailedCancel();
  failedBatch = batch;
  failedToast = toast ?? null;
  failedWatch = setInterval(() => {
    if (!isRunning()) forgetFailedCancel();
  }, STOP_WATCH_MS);
}

/** Drops the quit offer, its toast and its poll. */
function forgetFailedCancel() {
  failedBatch = null;
  if (failedWatch !== null) clearInterval(failedWatch);
  failedWatch = null;
  failedToast?.remove?.();
  failedToast = null;
}

async function askBeforeClose({
  isRunning, isCancelled = () => false, waitForStart = waitForBatchStart, cancelBatch = cancelCaptureBatch,
  whenSettled = whenBatchSettled, batch, onCancelFailed,
}) {
  const s = STRINGS.BATCH_CLOSE_MODAL;

  // Where the start stands now; only a start still on its way is waited for.
  // If Studio can't tell, it asks as it always did rather than cancel a
  // batch that may well be running.
  let state = await waitForStart(0).catch(() => 'sent');
  // Cancel Batch was pressed already: its end is waited for, as below, with
  // nothing left to ask or cancel.
  if (isCancelled()) {
    logFrontendEvent(s.WAITING_FOR_CANCEL_LOG);
    return cancelThenClose({
      isRunning, cancelBatch: async () => {}, whenSettled, batch, obs: state === 'needs_studio', onCancelFailed,
    });
  }
  if (state === 'pending') {
    const waited = await whileWaiting(
      () => waitForStart(START_WAIT_MS).catch(() => 'pending'),
      { ms: START_WAIT_MS, message: s.starting, canKeepOpen: true },
    );
    if (waited === KEPT_OPEN) return false;
    state = waited;
  }
  if (state === 'not_running' || !isRunning()) return true;

  if (batchRunsWithoutStudio(state)) {
    // No confirm button: Enter and Esc pick nothing, so neither can land on
    // the red one (#1981).
    const answer = await themedConfirm(s.MESSAGE, {
      title: s.TITLE,
      cancelLabel: s.KEEP_OPEN_BUTTON,
      choices: [
        // Red: it ends the batch, and the clip recording is cut short (#880).
        { id: CHOICE.CANCEL_AND_CLOSE, label: s.CANCEL_AND_CLOSE_BUTTON, destructive: true },
        // Accent fill: the answer that loses nothing, as Save Session First
        // is beside a red Remove (#1981).
        { id: CHOICE.CLOSE, label: s.CLOSE_BUTTON, primary: true },
      ],
    });
    if (answer === CHOICE.CLOSE) return true;
    if (answer !== CHOICE.CANCEL_AND_CLOSE) return false;
    logFrontendEvent(s.CANCEL_RUNNING_AND_CLOSE_LOG);
    return cancelThenClose({ isRunning, cancelBatch, whenSettled, batch, onCancelFailed });
  }

  const obs = state === 'needs_studio';
  const close = await themedConfirm(obs ? s.OBS_MESSAGE : s.NOT_STARTED_MESSAGE, {
    title: obs ? s.TITLE : s.NOT_STARTED_TITLE,
    confirmLabel: s.CANCEL_AND_CLOSE_BUTTON,
    cancelLabel: s.KEEP_OPEN_BUTTON,
    // Red: yes cancels the batch: a batch not yet started captures nothing,
    // and a running OBS batch stops after the clips it has (#880, #1981).
    destructive: true,
  });
  if (!close) return false;
  if (obs) logFrontendEvent(s.CANCEL_RUNNING_AND_CLOSE_LOG);
  return cancelThenClose({ isRunning, cancelBatch, whenSettled, batch, obs, onCancelFailed });
}

/**
 * Cancels the batch and resolves true once it has stopped and its take check
 * has marked its clips (each wait up to `CANCEL_WAIT_MS`). When the cancel
 * is refused or the batch still runs after `CANCEL_WAIT_MS`, resolves false
 * with a sticky error toast, handed to `onCancelFailed` (#1835); for an OBS
 * batch (`obs`) the toast says OBS may still be recording.
 */
async function cancelThenClose({
  isRunning, cancelBatch, whenSettled, batch, obs = false, onCancelFailed,
}) {
  const s = STRINGS.BATCH_CLOSE_MODAL;
  // Cancelled, the batch closes the game and records itself as cancelled,
  // so the next start has nothing to catch up on. The takes already recorded
  // are checked while it still reports running.
  let refusal = null;
  await whileWaiting(async () => {
    try {
      await cancelBatch();
    } catch (err) {
      refusal = err;
      return;
    }
    await untilStopped(isRunning, CANCEL_WAIT_MS);
    // The take check's result comes in its own event after the one that
    // says the batch stopped; closed before it, the clips already captured
    // would never be marked, as a cancelled batch leaves no catch-up (#1981).
    if (!isRunning()) await whenSettled(batch, CANCEL_WAIT_MS);
  }, { ms: CANCEL_WAIT_MS, message: s.CANCELLING, canKeepOpen: false });
  if (refusal === null && !isRunning()) return true;
  // The batch may still be alive: stay open, say why until dismissed (the
  // toast is logged by toast.js; the line says what Studio did). A second
  // close of this batch quits anyway.
  const seconds = CANCEL_WAIT_MS / 1000;
  logFrontendEvent(refusal === null ? s.cancelTimedOutLog(seconds) : s.cancelFailedLog(refusal));
  const text = refusal === null
    ? (obs ? s.cancelTimedOutObs : s.cancelTimedOut)(seconds)
    : (obs ? s.cancelFailedObs : s.cancelFailed)(refusal);
  const toast = showToast(text, 'error', 0, { sticky: true });
  onCancelFailed(toast);
  return false;
}

/** Forgets a failed cancel; for tests. */
export function resetBatchClosePrompt() {
  asking = false;
  forgetFailedCancel();
}
