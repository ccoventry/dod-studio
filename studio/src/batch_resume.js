// batch_resume.js
//
// Offers to capture the clips a batch never got to (#20). A batch that ran
// while Studio was closed is caught up on at the next start
// (batch_catch_up.js); when the game closed or crashed before the end, some
// of its clips have no take. This asks once whether to capture those now and,
// on yes, opens the batch's project if another one is open (its own
// unsaved-changes prompt first), ticks just those highlights and runs Start
// Capture Batch with all its usual checks.
//
// The batch's ids are all it needs: the manifest records which highlight
// each payload index is and the project it came from (#545). A batch with no
// project can only be resumed while its demos are in the open queue.

import { themedConfirm, isAnyDialogOpen } from './themed_confirm.js';
import { isSkipped, streakUid } from './take_index.js';
import { showToast } from './toast.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';
import { blockUids } from './batch_untick.js';

/** The ids of the highlights in `batch`'s blocks that have no take. */
export function uncapturedUids(batch) {
  return blockUids(batch, (batch?.blocks || []).filter((block) => !block.captured));
}

/** How many of `uids` are highlights in `demos`. */
export function countListed(demos, uids) {
  const wanted = new Set(uids);
  return (demos || []).reduce(
    (n, demo) => n + (demo.streaks || []).filter((s) => wanted.has(streakUid(demo.path, s))).length,
    0,
  );
}

/**
 * Ticks exactly the highlights in `demos` whose ids are in `uids` and unticks
 * every other one, in place, so Start Capture Batch captures just those.
 * Returns how many it ticked. A Skip highlight stays unticked: no batch takes
 * it (#44).
 */
export function applySelectOnly(demos, uids) {
  const wanted = new Set(uids);
  let ticked = 0;
  (demos || []).forEach((demo) => (demo.streaks || []).forEach((streak) => {
    streak.selected = wanted.has(streakUid(demo.path, streak)) && !isSkipped(streak);
    if (streak.selected) ticked += 1;
  }));
  return ticked;
}

/** The highlight in `demos` whose id is `uid`, or undefined. */
function highlightOf(demos, uid) {
  return (demos || []).flatMap((demo) => (demo.streaks || []).filter((s) => streakUid(demo.path, s) === uid))[0];
}

function fileName(path) {
  return fileNameOf(path) || path;
}

/** How often the offer looks again while another dialog is open or a batch runs. */
const POLL_MS = 500;

const defaultIo = {
  confirm: themedConfirm,
  dialogOpen: () => isAnyDialogOpen(),
  wait: (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }),
  toast: showToast,
  showHighlights: () => {
    switchNavTab('workspace');
    setCaptureDetailSubtab('highlights');
  },
};

/**
 * @param {object} app  What this needs: openProject(path) project_session's
 *   Open Recent route (resolves whether it opened), getSessionPath() the open
 *   project file or null, getDemos() the queue, onSelectionChange() to redraw
 *   the tables and mark the project unsaved, and startCapture(one) Start Capture
 *   Batch's click, for the highlight `one` alone if given, and
 *   isCaptureBusy() whether a batch is in its way (both capture_pane.js).
 *   `io` swaps the dialog and toasts out in tests.
 */
export function createBatchResume({
  openProject, getSessionPath, getDemos, onSelectionChange, startCapture, isCaptureBusy = () => false, io = defaultIo,
}) {
  /** The question, or null when there is nothing Studio could resume. */
  function question(batch, result, uids) {
    const S = STRINGS.BATCH_RESUME;
    const project = batch.project_path || null;
    if (!project && countListed(getDemos(), uids) === 0) return null;
    const left = result.total - result.captured;
    const [inProject, inQueue] = batch.one_alone ? [S.inProjectAlone, S.IN_QUEUE_ALONE] : [S.inProject, S.IN_QUEUE];
    const where = project ? inProject(fileName(project)) : inQueue;
    // Clips on a drive that isn't there are checked apart from the others.
    const message = batch.unchecked > 0 || batch.others_checked ? S.messageForSome : S.message;
    return `${message(result.captured, result.total, left)}\n\n${where}`;
  }

  /**
   * Asks whether to capture `batch`'s clips that have no take, and starts
   * that batch on yes. `result` is what batch_catch_up counted
   * (`{ captured, total }`). Resolves once the batch has been handed to
   * Start Capture Batch, or the offer was declined or impossible.
   */
  async function offer(batch, result) {
    const uids = uncapturedUids(batch);
    if (uids.length === 0) return;
    const S = STRINGS.BATCH_RESUME;
    const project = batch.project_path || null;
    for (;;) {
      // The offer can come at any time (when the old batch's game closes): a
      // dialog the user has open is answered first, or it would be replaced
      // and its caller never hear back. A batch of this Studio ends first
      // too: it can run for hours, and a yes would tick over it and could
      // close its game.
      while (io.dialogOpen?.() || isCaptureBusy()) await io.wait(POLL_MS);
      const text = question(batch, result, uids);
      if (!text) return;
      const yes = await io.confirm(text, { title: S.TITLE, confirmLabel: batch.one_alone ? S.CAPTURE_ONE_BUTTON : S.CAPTURE_BUTTON, cancelLabel: S.NOT_NOW_BUTTON });
      if (!yes) return;
      if (!isCaptureBusy() && project && project !== getSessionPath() && !(await openProject(project))) return;
      if (!isCaptureBusy()) break;
      // One started while it asked, or while the project opened.
      io.toast(S.ASKS_AGAIN, 'info');
    }
    // A clip that was captured alone is again, and the ticks stay.
    if (batch.one_alone) {
      const one = highlightOf(getDemos(), uids[0]);
      if (one && !isSkipped(one)) await startCapture(one);
      else io.toast(one ? S.ALL_SKIPPED : S.NONE_FOUND, 'error');
      return;
    }
    // Looked up before any tick is touched: with none to capture, they all stay.
    const there = uids.filter((uid) => {
      const streak = highlightOf(getDemos(), uid);
      return streak && !isSkipped(streak);
    });
    if (there.length === 0) {
      io.toast(countListed(getDemos(), uids) > 0 ? S.ALL_SKIPPED : S.NONE_FOUND, 'error');
      return;
    }
    applySelectOnly(getDemos(), uids);
    if (there.length < uids.length) io.toast(S.someLeftOut(uids.length - there.length, uids.length), 'warning', 12000);
    onSelectionChange();
    io.showHighlights();
    await startCapture();
  }

  return { offer };
}
