// batch_catch_up.js
//
// Marks the highlights of a capture batch that ran while Studio was closed
// (#545). The backend (`batch_catch_up.rs`) checks such a batch's takes on
// disk when Studio starts, or once the game closes if one is still running;
// this maps each take back to its highlights through the ids the batch's
// manifest recorded and marks them Captured, as capture_pane.js does at the
// end of a batch it watched. A take Render While Capturing rendered and
// deleted before Studio closed (#861: the backend's `rendered`) is marked
// Rendered: its clip is done, and that mark was lost with the unsaved project.
//
// A batch started from a project file is marked in that file, unless it is
// the project open right now: then it is marked in the open queue and saved
// with it, unless the project already had unsaved edits, which stay the
// user's to save (#1344). A project being opened meanwhile is waited for, and
// one opened while its file was being marked is marked too: its copy may be
// the file as it was before. A batch with no project is
// marked in the open queue, which matches only if those demos are loaded.
//
// A batch with clips on a drive that isn't there, its own or the project's,
// comes back at the next start with those clips alone (`unchecked`,
// catch_up_drives.rs): the others are dealt with now, once, and nothing is
// said of the rest but why, in one message for all batches. It has a button
// to give those clips up (catch_up_forget.js), and stays until it is answered
// or closed.
//
// Clips Studio would have rendered by itself had it been open are only counted in
// the message (catch_up_renders.js): it starts no render the user didn't ask for.
//
// Where its captured highlights are marked, in the open queue or in the file,
// they are also unticked (batch_untick.js), as at the end of a watched one.
//
// A batch that was dealt with but whose marks never reached the project's file
// comes back too (`marks_lost`, batch_marks.rs): Studio crashed, or the PC
// restarted, before the save, or the file could not be written. Those marks
// are made as any batch's, with words of their own, and nothing is said when
// the project turns out to have them. What came of each batch's marks goes back
// to the backend (batch_marks.js), so they aren't made once more.
//
// The new look shows the wait for the game and what came of the batch as it does a
// watched one's: onGameWait() for its Clips page, batch_results.js for its Last Batch.

import { listen } from '@tauri-apps/api/event';
import { catchUpUnwatchedBatches, checkWaitingClips, filesExist, logFrontendEvent, readProjectFile, unsavedBatchMarks, writeTextFile } from './ipc_bridge.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { streakUid, recordTake, setVerifiedStatus } from './take_index.js';
import { noteCapturedRange } from './captured_range.js';
import { captureOf, captureRateOf, attachCaptures, capturesToSave } from './take_record.js';
import { isProjectData, openProjectText, buildProjectFile, changeProjectFile } from './project_file.js';
import { updateSummary } from './project_migrations.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';
import { createBatchResume } from './batch_resume.js';
import { createBatchUntick, untickCaptured } from './batch_untick.js';
import { createForgetClips } from './catch_up_forget.js';
import { batchCaughtUp } from './batch_results.js';
import { clipsLeftToRender } from './catch_up_renders.js';
import { allHighlights } from './set_aside.js';
import { batchMarkedInProject, settleBatchMarks, watchOpenedProjects } from './batch_marks.js';

/** The event the backend sends once a running game has closed. */
const CATCH_UP_EVENT = 'batch_catch_up';

/** How long the "still running in the game" toast stays up. */
const WAITING_TOAST_MS = 10000;

/** How long the message that a drive was back after all stays up. */
const DRIVE_BACK_TOAST_MS = 8000;

/** How long the catch-up's own toast stays up when it leaves the user something
 *  to do: long enough to read what. */
const TO_DO_TOAST_MS = 12000;

/** How often the wait for a project being read looks again. */
const LOADING_POLL_MS = 50;

// Set while the backend waits for a running game to close before checking a
// batch from before Studio closed. Module state: capture_pane.js reads it.
let waitingForGame = false;
const waitWatchers = []; // onGameWait()'s

function setWaiting(waiting) {
  if (waiting === waitingForGame) return;
  waitingForGame = waiting;
  waitWatchers.forEach((watcher) => watcher());
}

/** Calls `watcher` when isBatchStillRunningInGame() changed. */
export function onGameWait(watcher) {
  waitWatchers.push(watcher);
}

/** Whether a batch from before Studio closed may still be capturing in an
 *  open game, unchecked: Start Capture Batch refuses until it has been. */
export function isBatchStillRunningInGame() {
  return waitingForGame;
}

// How many answers from the backend are being marked now, the offer to
// capture the rest included.
let applying = 0;
// The clips the old batch never got to are ticked, and Start Capture Batch
// runs its checks for them.
let startingRest = false;

/** Whether a batch from before Studio closed may still name highlights of
 *  the open queue by id: its demos must stay in it until it is done (#1963). */
export function isCatchUpPending() {
  return waitingForGame || applying > 0;
}

/** Whether clips of a batch from before Studio closed are still to be marked:
 *  a row must keep its demo's file until then, and until the offer to capture
 *  the rest has found its highlights. Not for the batch it then starts, which
 *  asks about demos on Google Drive as any does (#1993). */
export function isCatchUpMarking() {
  return waitingForGame || (applying > 0 && !startingRest);
}

async function startRest(startCapture) {
  startingRest = true;
  try {
    return await startCapture();
  } finally {
    startingRest = false;
  }
}

/**
 * Each captured block of `batch` as `{ takeKey, uids, meta, rendered }`, the
 * highlights it covers and whether its clip was rendered. A block can cover several highlights (overlapping ones are
 * recorded as one take).
 */
export function capturedTakes(batch) {
  const uids = batch?.streak_uids || [];
  return (batch?.blocks || [])
    .filter((block) => block.captured)
    .map((block) => ({
      takeKey: block.take_key,
      meta: {
        session_id: batch.session_id,
        capture_mode: batch.capture_mode,
        // The settings' own rate is the one the mode recorded at (the
        // manifest has no OBS rate); a manifest from before them has none.
        capture_fps: batch.capture_settings?.fps || captureRateOf(batch.capture_mode, batch),
        take_folder: block.take_folder,
        settings: batch.capture_settings,
      },
      uids: (block.source_streak_indices || []).map((i) => uids[i]).filter(Boolean),
      rendered: block.rendered === true,
    }))
    .filter((take) => take.uids.length > 0);
}

/**
 * Marks `batch`'s captured highlights in `demos` and records its takes in
 * `takeIndex`, both in place. Status only moves forward, with the same rule
 * as a watched batch: a hand-set Rendered is overruled, a verified one is
 * kept. Returns `{ captured, total, marked, markedRendered, changed }`;
 * `total` leaves out the clips left for a later start.
 */
export function applyCaughtUpBatch(batch, demos, takeIndex) {
  const takes = capturedTakes(batch);
  const held = new Set();
  (demos || []).forEach((demo) => allHighlights(demo).forEach((streak) => held.add(streakUid(demo.path, streak))));
  let changed = false;
  // Each highlight's status from its take: Rendered when that take's clip
  // was finished, else Captured.
  const wanted = new Map();
  // Highlights with a take from this batch that wasn't on them yet.
  const newlyTaken = new Set();
  takes.forEach(({ takeKey, uids, meta, rendered }) => {
    const known = new Set(takeKey ? takeIndex?.[takeKey] : []);
    uids.filter((uid) => !known.has(uid)).forEach((uid) => newlyTaken.add(uid));
    if (takeKey) {
      // A take counts as a change only when it adds a highlight this queue
      // holds: a batch of other demos, or one applied twice, changes nothing (#2041).
      const factsBefore = JSON.stringify(captureOf(takeIndex, takeKey) ?? null);
      recordTake(takeIndex, takeKey, uids, meta);
      // Facts that reach a take the index already knows are saved too.
      const factsChanged = JSON.stringify(captureOf(takeIndex, takeKey) ?? null) !== factsBefore;
      if (uids.some((uid) => held.has(uid) && (!known.has(uid) || factsChanged))) changed = true;
    }
    const status = rendered ? HIGHLIGHT_STATUS.RENDERED : HIGHLIGHT_STATUS.CAPTURED;
    uids.forEach((uid) => { if (wanted.get(uid) !== HIGHLIGHT_STATUS.RENDERED) wanted.set(uid, status); });
  });

  let marked = 0;
  let markedRendered = 0;
  (demos || []).forEach((demo) => {
    allHighlights(demo).forEach((streak) => {
      const uid = streakUid(demo.path, streak);
      const status = wanted.get(uid);
      if (!status) return;
      // The manifest doesn't say which Kill Range the batch was sent with. A clip marked
      // as it was captured, before Studio closed, has it already.
      if (newlyTaken.has(uid)) noteCapturedRange(streak, null);
      if (streak.status === HIGHLIGHT_STATUS.RENDERED && !streak.statusByHand) return;
      if (streak.statusByHand) changed = true;
      if (setVerifiedStatus(streak, status)) {
        marked += 1;
        if (status === HIGHLIGHT_STATUS.RENDERED) markedRendered += 1;
      }
    });
  });

  const total = (batch?.blocks || []).length;
  const captured = (batch?.blocks || []).filter((b) => b.captured).length;
  // Direct-to-video takes whose FFmpeg never started (#2082).
  const noVideo = (batch?.blocks || []).filter((b) => b.no_video && !b.captured).length;
  // Clips of another picture size than asked for (wrong_size_takes.rs).
  const wrongSize = (batch?.blocks || []).filter((b) => b.wrong_size && !b.captured).length;
  // OBS takes salvaged after OBS's stop failed (#2066).
  const obsSalvaged = (batch?.blocks || []).filter((b) => b.obs_salvaged && !b.captured).length;
  // OBS takes whose note can't be read.
  const obsStateUnreadable = (batch?.blocks || []).filter((b) => b.obs_state_unreadable && !b.captured).length;
  return { captured, total, marked, markedRendered, noVideo, wrongSize, obsSalvaged, obsStateUnreadable, changed: changed || marked > 0 };
}

/** `unfinished` less the missed clips whose highlights a later one of `batches`
 *  captured: those aren't offered again. */
function withoutCapturedLater({ batch, result }, batches) {
  const captured = new Set(batches.slice(batches.indexOf(batch) + 1).flatMap((one) => capturedTakes(one).flatMap((take) => take.uids)));
  const uidsOf = (block) => (block.source_streak_indices || []).map((i) => batch.streak_uids?.[i]);
  const blocks = batch.blocks.filter((block) => block.captured || !uidsOf(block).length || !uidsOf(block).every((uid) => captured.has(uid)));
  return { batch: { ...batch, blocks }, result: { ...result, total: result.total - (batch.blocks.length - blocks.length) } };
}

/** How many of `batch`'s takes have video that stops well before its end (#1105). */
function stoppedEarly(batch) {
  return (batch.blocks || []).filter((block) => block.short_take && !block.captured).length;
}

/** A take with no video (#2082) or of the wrong size is a set-up fault to fix:
 *  an error, and so is video that stops early, as after a watched batch. */
function toastKind(batch, result) {
  if (stoppedEarly(batch) > 0) return 'error';
  if (result.noVideo > 0 || result.wrongSize > 0 || result.obsSalvaged > 0 || result.obsStateUnreadable > 0) return 'error';
  return result.captured < result.total || batch.unchecked > 0 ? 'info' : 'success';
}

/** The catch-up toast's text for `batch` and its `result`, before its note.
 *  `left` is what catch_up_renders.js says of its clips still to render. */
function caughtUpText(batch, result, left) {
  const S = STRINGS.BATCH_CATCH_UP;
  const { unchecked = 0, others_checked: othersChecked } = batch;
  // Studio watched it and said then how each clip went.
  if (batch.watched) return result.marked > 0 || result.changed ? S.marksMade(result.marked, result.markedRendered) : S.marksNotMade;
  return S.caughtUp(result.captured, result.total, result.marked, result.markedRendered)
    + (left?.clips > 0 ? S.toRender(left.clips, left.copy) : '')
    + (stoppedEarly(batch) > 0 ? S.stoppedEarly(stoppedEarly(batch)) : '')
    + (result.noVideo > 0 ? S.noVideo(result.noVideo) : '')
    + (result.wrongSize > 0 ? S.wrongSize(result.wrongSize) : '')
    + (result.obsSalvaged > 0 ? S.obsSalvaged(result.obsSalvaged) : '')
    + (result.obsStateUnreadable > 0 ? S.obsStateUnreadable(result.obsStateUnreadable) : '')
    + (othersChecked ? S.OTHERS_CHECKED : '')
    + (unchecked > 0 ? S.someNotChecked(unchecked) : '');
}

const defaultIo = {
  catchUp: catchUpUnwatchedBatches,
  checkAgain: checkWaitingClips,
  readProject: readProjectFile,
  writeProject: writeTextFile,
  exists: filesExist,
  listen,
  toast: showToast,
  log: logFrontendEvent,
  showResult: batchCaughtUp,
  toRender: clipsLeftToRender,
  markedInProject: batchMarkedInProject,
  settleMarks: settleBatchMarks,
  unsavedMarks: unsavedBatchMarks,
  wait: (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }),
};

/**
 * @param {object} app  What this needs from main.js: getDemos() the queue,
 *   getTakeIndex(), getSessionPath() the open project file or null,
 *   isLoading() whether a project being opened is not the queue yet,
 *   onStatusChange() to re-render and mark the project unsaved, and for the
 *   offer to capture the rest (batch_resume.js) openProject(path),
 *   startCapture() and isCaptureBusy(). saveIfOnlyChange(change) from
 *   project_session.js saves the open project when the marks are its only change. `io` swaps the IPC,
 *   the toasts, the activity log (`io.log`) and Last Batch (`io.showResult`) out in
 *   tests, as well as the count of clips still to render (`io.toRender`), `resume` the
 *   offer, `forgetIo` the question and the IPC of giving clips up.
 *   `untick`'s own callback must not mark the project: applyBatch marks it once
 *   for the marks and the unticks together, and a second mark stops the save
 *   (#1984).
 */
export function createBatchCatchUp({
  getDemos, getTakeIndex, getSessionPath, onStatusChange, openProject, startCapture, isCaptureBusy, io = defaultIo,
  isLoading = () => false,
  saveIfOnlyChange = async (change) => ({ result: await change(), saved: false }),
  // applyBatch marks the project once for the marks and the unticks together:
  // saveIfOnlyChange saves only when it was marked exactly once (#1984).
  untick = createBatchUntick({ getDemos, onSelectionChange: () => {} }),
  resumeIo, // the offer's dialog and toasts, for tests
  resume = createBatchResume({ openProject, getSessionPath, getDemos, onSelectionChange: onStatusChange, startCapture: (one) => startRest(() => startCapture(one)), isCaptureBusy, io: resumeIo }),
  forgetIo,
}) {
  // Batches whose marks are being made or were made in this Studio. Opening a
  // project asks for those it lacks, which at a start are the ones in hand.
  const inHand = new Set();
  const waitingClips = createForgetClips({ toast: io.toast, lookAgain, ...forgetIo });

  /** Marks `batch` in the project file it came from. Returns a note for the toast. */
  async function applyToProjectFile(batch, path) {
    let isProject = true;
    try {
      let data;
      let result;
      let ticks;
      const raised = await changeProjectFile(path, (text) => {
        isProject = false; // until it reads as one
        const opened = openProjectText(text);
        ({ data } = opened);
        isProject = isProjectData(data);
        data.takeIndex = data.takeIndex || {};
        attachCaptures(data.takeIndex, data.takeCaptures);
        result = applyCaughtUpBatch(batch, data.demos || [], data.takeIndex);
        // One captured alone was not taken for its tick.
        ticks = batch.one_alone ? null : untickCaptured(data.demos, batch);
        if (ticks?.unticked > 0) result.changed = true;
        if (!result.changed) return null;
        data.takeCaptures = capturesToSave(data.takeIndex);
        return buildProjectFile(data, opened);
      }, { read: io.readProject, write: io.writeProject, exists: io.exists });
      if (!result.changed) {
        return { result, note: ` ${STRINGS.BATCH_CATCH_UP.nothingToMarkIn(fileNameOf(path) || path)}` };
      }
      if (ticks?.unticked > 0) logLine(STRINGS.BATCH_UNTICK.fileLogLine(fileNameOf(path) || path, ticks.unticked, ticks.shortLeft));
      const note = ` ${STRINGS.BATCH_CATCH_UP.projectUpdated(fileNameOf(path) || path)}`;
      if (!raised) return { result, note };
      if (raised.otherVersion) return { result, note: `${note} ${STRINGS.PROJECT_FILE.otherVersionNote(raised.backup)}`, otherVersion: true };
      const summary = await updateSummary(data.demos, data.takeIndex);
      return { result, note: `${note} ${STRINGS.PROJECT_FILE.updatedToast(summary, raised.backup)}` };
    } catch (err) {
      // A project that is gone, or a file that holds none, never takes the marks.
      const triesAgain = isProject && await fileIsThere(path);
      return {
        result: applyCaughtUpBatch(batch, [], {}),
        note: ` ${STRINGS.BATCH_CATCH_UP.projectNotUpdated(fileNameOf(path) || path, err?.message || err)}${triesAgain ? ` ${STRINGS.BATCH_CATCH_UP.TRIES_AGAIN}` : ''}`,
        failed: true,
        triesAgain,
      };
    }
  }

  /** Whether the file at `path` exists; one that can't be looked at may. */
  async function fileIsThere(path) {
    try {
      const [there] = await io.exists([path]);
      return there !== false;
    } catch {
      return true;
    }
  }

  function logLine(line) {
    Promise.resolve(io.log?.(line)).catch(() => {}); // best-effort: a lost log line is not worth a message
  }

  /** Resolves once no project is being read: until then getSessionPath()
   *  doesn't say yet which one is open. */
  async function projectLoaded() {
    while (isLoading()) await io.wait(LOADING_POLL_MS);
  }

  /** Toasts what came of `batch`, with `note` after it. `toRead`: the note
   *  names a file, so it stays up long enough to read. */
  async function tell(batch, result, note = '', kind = toastKind(batch, result), toRead = false) {
    // Once the marks are made: this reads the take folders, which can be slow.
    const left = await io.toRender?.(batch);
    const text = `${caughtUpText(batch, result, left)}${note}`;
    if (toRead || left?.clips > 0 || stoppedEarly(batch) > 0) io.toast(text, kind, TO_DO_TOAST_MS);
    else io.toast(text, kind);
  }

  /** For a batch made again that turned out to be in the project: its save had
   *  ended, and only the word that it did was lost. No news for the user. */
  function alreadyMarked(result) {
    logLine(STRINGS.BATCH_CATCH_UP.MARKS_ALREADY_THERE_LOG);
    return result;
  }

  /** Toasts what applyToProjectFile() did. Resolves what applyBatch() does. */
  async function reportFile(batch, { result, note, failed, triesAgain = false, otherVersion = false }) {
    if (triesAgain) inHand.delete(batch.session_id);
    else io.settleMarks?.([batch.session_id]);
    if (batch.marks_lost && !failed && !result.changed) return alreadyMarked(result);
    const warns = otherVersion && toastKind(batch, result) !== 'error';
    await tell(batch, result, note, failed ? 'error' : warns ? 'warning' : undefined, otherVersion);
    return failed ? null : result;
  }

  /** Marks `batch` and toasts what it found. Resolves its counts, or null
   *  when its project file could not be updated. `before` is what an earlier
   *  go did to that file, when its project was replaced before the marks' turn. */
  async function applyBatch(batch, before = null) {
    // Last Batch and the offer to capture the rest go by the open queue too.
    await projectLoaded();
    // Nothing to mark: the project's file, if it can be read at all, and the
    // open queue stay as they are.
    if (!(batch.blocks || []).some((block) => block.captured)) {
      const result = applyCaughtUpBatch(batch, [], {});
      logLine(STRINGS.BATCH_CATCH_UP.NOTHING_CAPTURED_LOG);
      await tell(batch, result);
      return result;
    }
    const project = batch.project_path;
    let inFile = before;
    if (project && project !== getSessionPath()) {
      inFile = await applyToProjectFile(batch, project);
      // The file has its marks from the earlier go: that is what to tell.
      if (before && !before.failed && !inFile.failed && !inFile.result.changed) inFile = before;
      await projectLoaded();
      if (project !== getSessionPath()) return reportFile(batch, inFile);
      // Opened while its file was being marked, perhaps read before the
      // marks were in it: without them its next save would wipe them.
    }
    const itsTakes = getTakeIndex();
    let open;
    const { result, saved } = await saveIfOnlyChange(() => {
      // Asked now: this waits its turn behind other work on the project (the
      // renders picked up as one opens), and another can be opened meanwhile. One
      // only renamed (Switch to .dodstudio, #528) keeps its take index.
      open = getSessionPath();
      const replaced = project && project !== open && getTakeIndex() !== itsTakes;
      if (isLoading() || replaced) return null;
      const marks = applyCaughtUpBatch(batch, getDemos(), getTakeIndex());
      // Its captured highlights are done: untick them when they are in the open queue.
      // One captured alone was not taken for its tick.
      if (!batch.one_alone && untick.apply(batch) > 0) marks.changed = true;
      if (marks.changed) onStatusChange();
      return marks;
    }, { madeChange: (marks) => !!marks?.changed });
    if (!result) return applyBatch(batch, inFile);
    if (inFile && !result.changed) return reportFile(batch, inFile);
    io.markedInProject?.(batch.session_id);
    if (batch.marks_lost && !result.changed) return alreadyMarked(result);
    let note = '';
    if (saved) note = ` ${STRINGS.BATCH_CATCH_UP.SAVED_OPEN_PROJECT}`;
    else if (!result.changed) note = ` ${STRINGS.BATCH_CATCH_UP.NOTHING_TO_MARK}`;
    let line;
    if (!result.changed) line = STRINGS.BATCH_CATCH_UP.NOTHING_TO_MARK_LOG;
    else if (saved) line = STRINGS.BATCH_CATCH_UP.savedLog(fileNameOf(open) || open);
    else if (!open) line = STRINGS.BATCH_CATCH_UP.NO_PROJECT_LOG;
    else line = STRINGS.BATCH_CATCH_UP.notSavedLog(STRINGS.BATCH_CATCH_UP.NOT_SAVED_NOT_ONLY_CHANGE);
    logLine(line);
    await tell(batch, result, note);
    return result;
  }

  /** Marks every batch, says which clips wait for a drive, then offers to
   *  capture what the newest one with clips missing never got to: one message
   *  and one question, not one per batch. */
  async function applyBatches(found) {
    const batches = (found || []).filter((batch) => !batch.marks_lost || !inHand.has(batch.session_id));
    batches.filter((batch) => batch.blocks?.length).forEach((batch) => inHand.add(batch.session_id));
    applying += 1;
    try {
      let unfinished = null;
      for (const batch of batches) {
        // All its clips wait for their drive: nothing to mark, and neither
        // missing (Last Batch) nor to be captured again.
        if (batch.unchecked > 0 && !batch.blocks?.length) continue;
        const result = await applyBatch(batch);
        io.showResult?.(batch, getDemos());
        // One Studio watched had its own word on the clips it left out.
        if (result && result.captured < result.total && !batch.watched) unfinished = { batch, result };
      }
      waitingClips.tell(batches.filter((batch) => batch.unchecked > 0));
      if (unfinished) {
        const { batch, result } = withoutCapturedLater(unfinished, batches);
        if (result.captured < result.total) await resume.offer(batch, result);
      }
    } finally {
      applying -= 1;
    }
  }

  /** Looks for the clips of `waiting`, batches with clips that wait for a
   *  drive, once more. With a drive back, the clips on it are marked, whatever
   *  still waits is said again, and this resolves null. Otherwise it resolves
   *  the batches that do wait: not one another window has settled since. */
  async function lookAgain(waiting) {
    applying += 1; // the clips it finds are still to be marked (isCatchUpPending)
    // A drive that sleeps takes seconds.
    const looking = io.toast(STRINGS.BATCH_CATCH_UP.LOOKING_AGAIN, 'info', 0, { sticky: true });
    try {
      // The clips an earlier start checked come along (`earlier`): with no
      // other, their marks are made already, and no drive is back.
      const batches = (await io.checkAgain(waiting.map((batch) => batch.session_id)))
        .map((batch) => (batch.earlier > 0 && batch.earlier === batch.blocks.length ? { ...batch, blocks: [], earlier: 0 } : batch));
      looking?.remove();
      const found = batches.reduce((n, batch) => n + (batch.blocks?.length || 0) - (batch.earlier || 0), 0);
      if (found === 0) return batches.filter((batch) => batch.unchecked > 0);
      io.toast(STRINGS.BATCH_CATCH_UP.driveBack(found), 'info', DRIVE_BACK_TOAST_MS);
      await applyBatches(batches);
      return null;
    } finally {
      looking?.remove();
      applying -= 1;
    }
  }

  /** Makes the marks that the project just opened still lacks. */
  async function markOpenedProject(path) {
    const batches = await io.unsavedMarks(path);
    if (batches?.length > 0) await applyBatches(batches);
  }

  /** Run once at startup, before any batch of this Studio's own. */
  async function start() {
    applying += 1;
    watchOpenedProjects(markOpenedProject);
    // Listening before asking: the game can close between the backend's look
    // and its reply, so the event may come first, and then there is nothing
    // left to wait for.
    let checkedAfterGame = false;
    // Unheard, the end of the wait would never clear the refusal, so Start
    // is only held while the event can arrive.
    const listening = await io.listen(CATCH_UP_EVENT, (event) => {
      checkedAfterGame = true;
      setWaiting(false);
      return applyBatches(event.payload);
    }).then(() => true, (err) => {
      console.error(`Failed to register ${CATCH_UP_EVENT} listener:`, err);
      return false;
    });
    try {
      const found = await io.catchUp();
      if (found?.waiting_for_game && listening && !checkedAfterGame) {
        setWaiting(true);
        io.toast(STRINGS.BATCH_CATCH_UP.WAITING_FOR_GAME, 'info', WAITING_TOAST_MS);
      }
      await applyBatches(found?.batches);
    } catch (err) {
      io.toast(STRINGS.BATCH_CATCH_UP.checkFailed(err), 'error');
    } finally {
      applying -= 1;
    }
  }

  return { start, applyBatches };
}
