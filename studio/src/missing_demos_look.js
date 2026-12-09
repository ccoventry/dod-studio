// missing_demos_look.js
// Looking for missing demos when the user asks (#1964):
// - Look again, for every missing demo or one row: checks each where it was,
//   then searches for moved ones as opening the project does.
// - After Locate… matched a demo, the others missing are looked for near it.
// Demos found somewhere else are offered in one list, a tick on each
// (moved_demos_dialog.js). The look the window's focus starts is
// demo_file_recheck.js's.
//
// One look at a time. It can take long on a drive that is slow to answer, so
// what it was asked about may have changed when it ends: only rows still in
// the queue, still missing and at the path that was asked about are touched
// (project_demos.js), and a look whose rows all left says nothing.

import { filesExist, logFrontendEvent } from './ipc_bridge.js';
import { fileChanges } from './demo_file_recheck_logic.js';
import { projectFolders } from './project_paths.js';
import { queueProgress } from './queue_progress.js';
import { askMovedDemos, movedDemoEntry } from './moved_demos_dialog.js';
import { isAnyDialogOpen } from './themed_confirm.js';
import { showToast } from './toast.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** How long a look's result stays up. */
const RESULT_TOAST_MS = 10000;

/** How often an offer looks whether the dialog on screen has closed. */
const DIALOG_POLL_MS = 200;

const nameOf = (demo) => demo.name || fileNameOf(demo.path);

/**
 * What became of the rows a look was asked about. `asked` holds each with
 * the path it had when the look started; rows that left the queue count for
 * nothing. `queued` is how many are still in it.
 */
function lookOutcome(asked, demos) {
  const inQueue = new Set(demos);
  const rows = asked.filter(({ demo }) => inQueue.has(demo));
  const missing = rows.filter(({ demo }) => demo.missing).map(({ demo }) => demo);
  const here = rows.filter(({ demo }) => !demo.missing);
  const back = here.filter(({ demo, path }) => demo.path === path).map(({ demo }) => demo);
  return { queued: rows.length, missing, back, moved: here.length - back.length };
}

/**
 * @param {object} app
 *   getDemos() the queue; projectDemos project_demos.js's lookForMoved,
 *   relocateFound and markDemosBack; focusLookDone() resolves once a look the
 *   window's focus started is over; getProjectPath() the open project's file;
 *   refreshQueue(changed) redraws the queue; isHeld() whether a capture batch
 *   runs or is starting; isOpening() whether a project is being opened, its
 *   questions included; onReturned(demos) told which are back in their
 *   place. `exists`, `ask`, `progress`, `isDialogOpen`, `wait` and `now` are
 *   for tests.
 */
export function createMissingDemosLook({
  getDemos, projectDemos, focusLookDone = async () => {}, getProjectPath = () => null, refreshQueue,
  isHeld = () => false, isOpening = () => false, onReturned = () => {},
  exists = filesExist, ask = askMovedDemos, progress = queueProgress(), isDialogOpen = isAnyDialogOpen,
  wait = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }), now = Date.now,
}) {
  const S = STRINGS.MISSING_DEMOS;
  // The look under way: `{ rows, text, job }`, its rows, the step it is on and
  // its place on the progress line.
  let running = null;

  // A look whose rows have all left the queue (another project was opened) is
  // left to end by itself: on a drive that doesn't answer that can take
  // minutes, and the open project's own missing demos can be looked for.
  function dropLookOfGoneRows() {
    if (!running || getDemos().some((d) => running.rows.has(d))) return;
    progress.end(running.job);
    running = null;
  }

  // Runs `work(step)` as the one look, its step on the queue's progress line
  // and on the missing line. `step(text)` names the next step; `step(null)`
  // takes the progress down while a question is open.
  async function asTheLook(rows, text, work) {
    const look = { rows: new Set(rows), text, job: progress.begin({ text }) };
    running = look;
    const step = (next) => {
      look.text = next;
      if (next === null) progress.end(look.job);
      else progress.show(look.job, { text: next });
      refreshQueue(false);
    };
    refreshQueue(false);
    try {
      return await work(step);
    } finally {
      if (running === look) running = null;
      progress.end(look.job);
      refreshQueue(false);
    }
  }

  // Offers the files found for `rows`, once no other dialog is open. Resolves
  // `{ held }` when a batch kept it from asking, else to relocateFound's
  // answer for the ones chosen.
  async function offer(rows, texts) {
    while (isDialogOpen() && !isOpening()) await wait(DIALOG_POLL_MS);
    const queued = new Set(getDemos());
    const open = rows.filter((d) => queued.has(d) && d.missing && d.foundAt);
    const nothing = { held: false, used: [], gone: [] };
    // Opening: these rows are about to leave, and the project being opened
    // asks its own questions.
    if (open.length === 0 || isOpening()) return nothing;
    // Start Capture Batch asks about its own missing demos, and a running
    // batch names its highlights by path.
    if (isHeld()) return { ...nothing, held: true };
    logFrontendEvent(S.foundLog(open.length, open.map(nameOf)));
    const chosen = await ask(open.map((d) => movedDemoEntry(d.path, d.foundAt)), texts(open.length));
    logFrontendEvent(S.answerLog(chosen.length, open.length));
    if (chosen.length === 0) return nothing;
    const done = await projectDemos.relocateFound(chosen.map((i) => open[i]));
    if (!done) showToast(S.FOUND_CHECK_FAILED, 'error', RESULT_TOAST_MS);
    return { ...nothing, ...done };
  }

  // The rows of `asked` whose file is in its place again lose the missing
  // state. False when the files couldn't be checked.
  async function checkInPlace(asked) {
    const answer = await exists(asked.map(({ path }) => path));
    if (!Array.isArray(answer)) return false;
    const queued = new Set(getDemos());
    projectDemos.markDemosBack(fileChanges(asked, answer).back.filter((d) => queued.has(d)));
    return true;
  }

  function sayResult(asked, { held, startedAt, oneRow }) {
    const outcome = lookOutcome(asked, getDemos());
    if (outcome.queued === 0 || isOpening()) {
      logFrontendEvent(S.LOOK_REPLACED_LOG);
      return;
    }
    const { moved, missing } = outcome;
    const back = outcome.back.length;
    logFrontendEvent(S.lookEndLog({ back, moved, missing: missing.length, ms: now() - startedAt }));
    const notes = [S.result({ back, moved, missing: missing.length, name: oneRow })];
    const found = missing.filter((d) => d.foundAt).length;
    if (held) notes.push(S.HELD_NOTE);
    if (found > 0) notes.push(S.foundNote(found));
    if (missing.some((d) => d.searchStopped)) notes.push(STRINGS.MAIN.SEARCH_STOPPED_NOTE);
    if (missing.some((d) => d.onlineOnly)) notes.push(S.ONLINE_ONLY_NOTE);
    showToast(notes.join(' '), missing.length > 0 ? 'warning' : 'success', RESULT_TOAST_MS);
  }

  async function lookNow(asked, step) {
    // The click that brought the window back also started a focus look:
    // what that finds is part of this one's answer.
    await focusLookDone();
    if (!(await checkInPlace(asked))) return { failed: true };
    const still = lookOutcome(asked, getDemos()).missing;
    if (still.length === 0) return { held: false };
    step(S.searching(still.length));
    const answer = await projectDemos.lookForMoved(still, {
      projectPath: getProjectPath(), folders: projectFolders(getDemos()),
    });
    if (!answer) return { failed: true };
    step(null);
    const { held } = await offer(answer.found, (n) => ({
      title: S.MOVED_TITLE, message: S.movedMessage(n), cancelLabel: S.MOVED_CANCEL,
    }));
    return { held };
  }

  /**
   * Looks for missing demos again: all of them, or only `row`. Says what it
   * found. Does nothing while a look runs.
   */
  async function lookAgain(row = null) {
    dropLookOfGoneRows();
    if (running) return;
    if (isOpening()) {
      showToast(S.STILL_OPENING, 'info');
      return;
    }
    const asked = getDemos().filter((d) => d.missing && (!row || d === row)).map((demo) => ({ demo, path: demo.path }));
    if (asked.length === 0) return;
    const oneRow = row ? nameOf(row) : null;
    const startedAt = now();
    logFrontendEvent(S.lookStartLog(asked.length));
    await asTheLook(asked.map(({ demo }) => demo), S.checking(asked.length), async (step) => {
      const { failed, held } = await lookNow(asked, step);
      if (failed) {
        logFrontendEvent(S.LOOK_FAILED_LOG);
        showToast(S.LOOK_FAILED, 'error', RESULT_TOAST_MS);
      } else {
        sayResult(asked, { held, startedAt, oneRow });
      }
      const { back } = lookOutcome(asked, getDemos());
      if (back.length > 0) onReturned(back);
    });
  }

  function whyNotNow() {
    if (running) return S.OTHERS_SKIPPED_LOOKING;
    if (isHeld()) return S.OTHERS_SKIPPED_BATCH;
    return isOpening() ? S.OTHERS_SKIPPED_OPENING : null;
  }

  /**
   * After a missing demo was located by hand (`from` its old path, `to` its
   * new one) and matched: looks for the other missing demos near it and
   * offers those found. Resolves once the offer is answered, so a caller
   * asking about one missing demo after another (Review) sees the answer.
   */
  async function offerOthers({ from, to }) {
    const others = getDemos().filter((d) => d.missing && d.file_key);
    if (others.length === 0) return;
    dropLookOfGoneRows();
    const why = whyNotNow();
    if (why) {
      logFrontendEvent(S.othersSkippedLog(others.length, why));
      return;
    }
    const startedAt = now();
    await asTheLook(others, S.searchingNear(others.length), async (step) => {
      const answer = await projectDemos.lookForMoved(others, { near: { from, to } });
      if (!answer) {
        showToast(S.LOOK_FAILED, 'error', RESULT_TOAST_MS);
        return;
      }
      const { found, unfound, back } = answer;
      logFrontendEvent(S.othersLog({ located: fileNameOf(to), others: others.length, found: found.length, ms: now() - startedAt }));
      step(null);
      if (back.length > 0) {
        showToast(S.result({ back: back.length, missing: getDemos().filter((d) => d.missing).length }), 'success', RESULT_TOAST_MS);
        onReturned(back);
      }
      const { used, gone } = await offer(found, (n) => ({
        title: S.OTHERS_TITLE, message: S.othersMessage(n, fileNameOf(to)), cancelLabel: S.OTHERS_CANCEL,
      }));
      if (used.length > 0) showToast(STRINGS.MAIN.relocatedDemosToast(used.length), 'success');
      if (gone.length > 0) showToast(STRINGS.MAIN.foundCopiesGoneToast(gone), 'warning', RESULT_TOAST_MS);
      const unread = unfound.filter((m) => m.online_only).length;
      if (unread > 0) showToast(S.othersOnlineOnly(unread), 'warning', RESULT_TOAST_MS);
      if (unfound.some((m) => m.search_stopped_early)) showToast(S.OTHERS_STOPPED, 'warning', RESULT_TOAST_MS);
    });
  }

  return {
    lookAgain,
    offerOthers,
    dropLookOfGoneRows,
    /** Whether a look the user asked for is under way, its question included. */
    isLooking: () => running !== null,
    /** The step the look is on; null when none runs or its question is open. */
    stepText: () => running?.text ?? null,
    /** Whether the look under way is about `demo`. */
    isLookingFor: (demo) => running?.rows.has(demo) === true,
  };
}
