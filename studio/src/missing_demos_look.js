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

import { logFrontendEvent } from './ipc_bridge.js';
import { projectFolders } from './project_paths.js';
import { queueProgress } from './queue_progress.js';
import { askMovedDemos, movedDemoEntry } from './moved_demos_dialog.js';
import { isAnyDialogOpen } from './themed_confirm.js';
import { isPickingPath } from './pick_path.js';
import { showToast } from './toast.js';
import { watchWork } from './running_work.js';
import { toastReadMs } from './toast_time.js';
import { fileNameOf, samePath } from './path_display.js';
import { STRINGS } from './strings.js';

/** How often an offer looks whether the dialog on screen has closed. */
const DIALOG_POLL_MS = 200;

/** Where the focus goes when the list closes: the line's Look again, which is
 *  disabled while the look runs and had already lost the focus as the list
 *  opened (a row's own is redrawn by then), or the queue once nothing is
 *  missing and the line has gone (#2420). The table is made focusable from
 *  code only when it is the one returned, so a click on it otherwise leaves
 *  the focus where it was. */
function lookAgainOrQueue() {
  const lookAgain = document.querySelector('#look-again-btn');
  if (lookAgain?.isConnected && lookAgain.getClientRects().length > 0) return [lookAgain];
  const table = document.querySelector('#master-demo-table');
  if (table) table.tabIndex = -1;
  return [table];
}

const nameOf = (demo) => demo.name || fileNameOf(demo.path);
const toastToRead = (text, type) => showToast(text, type, toastReadMs(text));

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
 *   getDemos() the queue; projectDemos project_demos.js's lookForMoved and
 *   relocateFound; focusLookDone() resolves once a look the
 *   window's focus started is over; getProjectPath() the open project's file;
 *   refreshQueue(changed) redraws the queue, and redrawLine() only the line
 *   above it, for a count that changes many times a second; isHeld() whether a capture batch
 *   runs or is starting; isOpening() whether a project is being opened, its
 *   questions included; onReturned(demos) told which are back in their
 *   place. `ask`, `progress`, `isDialogOpen`, `wait` and `now` are for tests.
 */
export function createMissingDemosLook({
  getDemos, projectDemos, focusLookDone = async () => {}, getProjectPath = () => null, refreshQueue, redrawLine = () => {},
  isHeld = () => false, isOpening = () => false, onReturned = () => {},
  ask = askMovedDemos, progress = queueProgress(), isDialogOpen = () => isAnyDialogOpen() || isPickingPath(),
  wait = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }), now = Date.now,
}) {
  const S = STRINGS.MISSING_DEMOS;
  // The look under way: `{ rows, text, job }`, its rows, the step it is on and
  // its place on the progress line.
  let running = null;

  // The last demo located by hand, `{ demo, from, to }`: the folders beside
  // its own are found through it alone, so Look again goes by it too.
  let located = null;

  // The rows a message already said are in the cloud and what to do: demos
  // located one after another there would each bring it up again.
  const toldInCloud = new WeakSet();

  // `located` as the search takes it, while its row is in the queue and where
  // it was located; null otherwise (another project was opened).
  function movedAlong() {
    if (!located || !getDemos().includes(located.demo) || !samePath(located.demo.path, located.to)) return null;
    return { from: located.from, to: located.to };
  }

  // A look whose rows have all left the queue (another project was opened) is
  // left to end by itself: on a drive that doesn't answer that can take
  // minutes, and the open project's own missing demos can be looked for.
  function dropLookOfGoneRows() {
    if (!running || getDemos().some((d) => running.rows.has(d))) return;
    progress.end(running.job);
    running = null;
  }

  // Runs `work(step, count)` as the one look, its step on the queue's progress
  // line and on the missing line. `step(text)` names the next step;
  // `step(null)` takes the progress down while a question is open. `count` is
  // for a text that only counts on: it leaves the queue's rows undrawn.
  async function asTheLook(rows, text, work) {
    const look = { rows: new Set(rows), text, job: progress.begin({ text }) };
    running = look;
    const step = (next) => {
      look.text = next;
      if (next === null) progress.end(look.job);
      else progress.show(look.job, { text: next });
      refreshQueue(false);
    };
    const count = (next) => {
      look.text = next;
      progress.show(look.job, { text: next });
      redrawLine();
    };
    refreshQueue(false);
    try {
      return await work(step, count);
    } finally {
      if (running === look) running = null;
      progress.end(look.job);
      refreshQueue(false);
    }
  }

  // Offers the files found for `rows`, once no other dialog is open. Resolves
  // `{ held, used }`: whether a batch kept it from asking, and the rows
  // pointed at their file. Says which of the chosen files couldn't be used.
  async function offer(rows, texts) {
    const nothing = { held: false, used: [] };
    let open;
    for (;;) {
      const queued = new Set(getDemos());
      open = rows.filter((d) => queued.has(d) && d.missing && d.foundAt);
      // Opening: these rows are about to leave, and the project being opened
      // asks its own questions.
      if (open.length === 0 || isOpening()) return nothing;
      // Start Capture Batch asks about its own missing demos, and a running
      // batch names its highlights by path.
      if (isHeld()) return { ...nothing, held: true };
      if (!isDialogOpen()) break;
      await wait(DIALOG_POLL_MS);
    }
    logFrontendEvent(S.foundLog(open.length, open.map(nameOf)));
    const chosen = await ask(open.map((d) => movedDemoEntry(d.path, d.foundAt)), { ...texts(open.length), returnTo: lookAgainOrQueue });
    logFrontendEvent(S.answerLog(chosen.length, open.length));
    if (chosen.length === 0) return nothing;
    const done = await projectDemos.relocateFound(chosen.map((i) => open[i]));
    if (!done) toastToRead(S.FOUND_CHECK_FAILED, 'error');
    if (done?.gone.length > 0) toastToRead(STRINGS.MAIN.foundCopiesGoneToast(done.gone), 'warning');
    return { held: false, used: done?.used ?? [] };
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
    const stopped = missing.filter((d) => d.searchStopped).length;
    if (stopped > 0) notes.push(S.searchStoppedNote(stopped));
    const online = missing.filter((d) => d.onlineOnly).length;
    if (online > 0) notes.push(S.onlineOnlyNote(online));
    const damaged = missing.filter((d) => d.damagedFound).length;
    if (damaged > 0) notes.push(S.damagedFoundNote(damaged));
    toastToRead(notes.join(' '), missing.length > 0 ? 'warning' : 'success');
  }

  // lookForMoved's `onSamePlace`: counts, then says `text` again.
  const countSamePlace = (count, text) => ({ done, total }) => count(done < total ? S.samePlace(done, total) : text());

  async function lookNow(asked, step, count) {
    // The click that brought the window back also started a focus look:
    // what that finds is part of this one's answer.
    await focusLookDone();
    const still = lookOutcome(asked, getDemos()).missing;
    if (still.length === 0) return { held: false };
    // One call checks where each was and searches for those still gone, so a
    // drive that doesn't answer is waited for once.
    let searched = 0;
    const answer = await projectDemos.lookForMoved(still, {
      projectPath: getProjectPath(),
      folders: projectFolders(getDemos()),
      moved: movedAlong(),
      onSearch: (n) => {
        searched = n;
        step(S.searching(n));
      },
      onSamePlace: countSamePlace(count, () => S.searching(searched)),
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
    await asTheLook(asked.map(({ demo }) => demo), S.checking(asked.length), async (step, count) => {
      const { failed, held } = await lookNow(asked, step, count);
      if (failed) {
        logFrontendEvent(S.LOOK_FAILED_LOG);
        toastToRead(S.LOOK_FAILED, 'error');
      } else {
        sayResult(asked, { held, startedAt, oneRow });
      }
      const { back } = lookOutcome(asked, getDemos());
      if (back.length > 0) onReturned(back);
    });
  }

  // Says that `rows`, others than the one located, may be files in the cloud:
  // with what to do about it the first time, in a few words after that.
  function sayInCloud(rows) {
    if (rows.length === 0) return;
    const told = rows.every((d) => toldInCloud.has(d));
    rows.forEach((d) => toldInCloud.add(d));
    if (told) toastToRead(S.othersStillOnlineOnly(rows.length), 'info');
    else toastToRead(S.othersOnlineOnly(rows.length), 'warning');
  }

  function whyNotNow() {
    if (running) return S.OTHERS_SKIPPED_LOOKING;
    if (isHeld()) return S.OTHERS_SKIPPED_BATCH;
    return isOpening() ? S.OTHERS_SKIPPED_OPENING : null;
  }

  /**
   * After a missing demo was located by hand (`from` its old path, `to` its
   * new one) and matched: looks for the other missing demos near it and
   * offers those found, or says why it didn't look. Resolves once the offer is answered, so a caller
   * asking about one missing demo after another (Review) sees the answer.
   */
  async function offerOthers({ from, to }) {
    located = { demo: getDemos().find((d) => d.path === to), from, to };
    const others = getDemos().filter((d) => d.missing && d.file_key);
    if (others.length === 0) return;
    dropLookOfGoneRows();
    const why = whyNotNow();
    if (why) {
      logFrontendEvent(S.othersSkippedLog(others.length, why));
      toastToRead(S.othersSkipped(others.length, why), 'warning');
      return;
    }
    const startedAt = now();
    const text = S.searchingNear(others.length);
    await asTheLook(others, text, async (step, count) => {
      const answer = await projectDemos.lookForMoved(others, {
        moved: { from, to }, nearMoved: true, onSamePlace: countSamePlace(count, () => text),
      });
      if (!answer) {
        toastToRead(S.LOOK_FAILED, 'error');
        return;
      }
      const { found, unfound, back } = answer;
      logFrontendEvent(S.othersLog({ located: fileNameOf(to), others: others.length, found: found.length, ms: now() - startedAt }));
      step(null);
      if (back.length > 0) {
        toastToRead(S.result({ back: back.length, missing: getDemos().filter((d) => d.missing).length }), 'success');
        onReturned(back);
      }
      const { used } = await offer(found, (n) => ({
        title: S.OTHERS_TITLE, message: S.othersMessage(n, fileNameOf(to)), cancelLabel: S.OTHERS_CANCEL,
      }));
      if (used.length > 0) showToast(STRINGS.MAIN.relocatedDemosToast(used.length), 'success');
      sayInCloud(unfound.filter((m) => m.online_only).map((m) => m.demo));
      const damaged = unfound.filter((m) => m.ends_differ).length;
      if (damaged > 0) toastToRead(S.damagedFoundNote(damaged), 'warning');
      if (unfound.some((m) => m.search_stopped_early)) toastToRead(S.OTHERS_STOPPED, 'warning');
    });
  }

  watchWork('findMissing', () => running !== null);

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
