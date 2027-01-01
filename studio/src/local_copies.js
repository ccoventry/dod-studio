// local_copies.js
// Demos on Google Drive, before the game plays them (#1993). The game reads a
// demo in many small pieces and Google Drive answers each one slowly, so one
// that loads in seconds from this PC takes minutes there, "Available offline"
// or not. Before a review, a Launch Preview, a capture batch or a row's Watch
// in Game and Test Capture, one question covers all the Google Drive demos in
// it: copy them to this PC, or play them from Drive anyway.
//
// A copied demo's row points at its copy from then on, through the same steps
// as a demo located by hand (project_demos.js), so its highlights, marks,
// notes and captured clips stay with it, and it is never asked about again.
// The rows move together when the copy job ends, each only to a whole copy.
// The original is never touched. A demo that a running review or a batch from
// before Studio closed still names by its old file is not asked about and its
// row doesn't move: their answers and clips would no longer find it.
// A demo played from Drive anyway isn't asked about again until Studio is
// restarted.
//
// The copies go to a folder the user picks once, the game folder unless they
// change it. The backend finds the demos and copies them
// (native::local_copies); local_copies_dialog.js draws the window.

import {
  demosOnGoogleDrive, localCopyRoom, startLocalCopies, cancelLocalCopies, logFrontendEvent,
} from './ipc_bridge.js';
import { ANSWER, askLocalCopies, showCopyProgress } from './local_copies_dialog.js';
import { knownDemo } from './demo_identity.js';
import { defaultCandidates, pickPath } from './pick_path.js';
import { pathKey, samePath } from './path_display.js';
import { showToast } from './toast.js';
import { toastReadMs } from './toast_time.js';
import { STRINGS } from './strings.js';
import { isPicked } from './capture_pick.js';

// The folder the last copies went to (settings' `local_copy_folder`); '' until
// the first.
let copyFolder = '';

export function getLocalCopyFolder() {
  return copyFolder;
}

export function setLocalCopyFolder(folder) {
  copyFolder = typeof folder === 'string' ? folder : '';
}

// How long after Cancel the window waits for the copy to stop. A read of a
// file Google Drive can't fetch may not come back for much longer.
const STOP_WAIT_MS = 5000;

const pickCopyFolder = (current) => pickPath({
  field: 'project.local_copies',
  current,
  directory: true,
  multiple: false,
  title: STRINGS.LOCAL_COPIES.PICK_TITLE,
});

/**
 * @param {object} app
 *   getDemos() the queue; useLocalCopies(copies) project_demos.js's, which
 *   points rows at their copies; getGame() `{ hlPath, gameFolder }`, for the
 *   folder suggested first; persist() saves the settings; isHeld() says
 *   whether a capture batch starts or runs, isInUse(path) whether a review, or
 *   a batch from before Studio closed, names a row's demo by that file. `io`,
 *   `ask`, `showProgress`, `toast` and `stopWaitMs` are for tests.
 * @returns {{ offer, offerFor, thenOffer, batchReady }}
 */
export function createLocalCopies({
  getDemos, useLocalCopies, getGame, persist = async () => {}, isHeld = () => false, isInUse = () => false,
  io = { demosOnGoogleDrive, localCopyRoom, startLocalCopies, cancelLocalCopies },
  ask = askLocalCopies, showProgress = showCopyProgress, toast = showToast, log = logFrontendEvent,
  stopWaitMs = STOP_WAIT_MS,
}) {
  const S = STRINGS.LOCAL_COPIES;
  // The paths answered with "Play from Drive anyway".
  const playedFromDrive = new Set();
  // One question or copy at a time: a second one would copy the demos twice.
  let busy = false;
  const toastToRead = (text, type) => toast(text, type, toastReadMs(text));

  // The rows of `demos` to ask about, `[{ demo, path, bytes }]`.
  async function rowsOnDrive(demos, inUse) {
    const askable = demos.filter((d) => !d.missing && !playedFromDrive.has(pathKey(d.path)));
    if (askable.length === 0) return [];
    const byPath = new Map(askable.map((demo) => [demo.path, demo]));
    const onDrive = await io.demosOnGoogleDrive([...byPath.keys()]);
    const rows = (onDrive || []).map(({ path, bytes }) => ({ demo: byPath.get(path), path, bytes }));
    const free = rows.filter(({ path }) => !inUse(path));
    if (free.length < rows.length) log(S.inUseLog(rows.length - free.length));
    return free;
  }

  /**
   * Asks about those of `demos` (rows) that are on Google Drive and copies
   * them if the user says so. Resolves whether to go on: true when there was
   * nothing to ask, every demo has its copy or they play from Drive; false
   * when the user cancelled, a demo couldn't be copied (which has been said),
   * or another question is still open. `forBatch`: Start Capture Batch asks,
   * so the batch that is starting is its own and names no row yet.
   */
  async function offer(demos, { forBatch = false } = {}) {
    const inUse = (path) => (!forBatch && isHeld()) || isInUse(path);
    const rows = await rowsOnDrive(demos, inUse);
    if (rows.length === 0) return true;
    if (busy) return false;
    busy = true;
    try {
      return await askAbout(rows, inUse);
    } finally {
      busy = false;
    }
  }

  async function askAbout(rows, inUse) {
    const paths = rows.map((r) => r.path);
    const { answer, folder } = await ask({
      demos: rows,
      folder: copyFolder || defaultCandidates('demos', getGame())[0] || '',
      roomOf: (candidate) => io.localCopyRoom(candidate, paths, getDemos().map((d) => d.path)),
      pickFolder: pickCopyFolder,
    });
    if (answer === ANSWER.COPY) {
      log(S.askedLog(rows.length, S.ANSWER_COPY));
      return copyRows(rows, folder, inUse);
    }
    if (answer === ANSWER.PLAY) {
      log(S.askedLog(rows.length, S.ANSWER_PLAY));
      paths.forEach((path) => playedFromDrive.add(pathKey(path)));
      return true;
    }
    log(S.askedLog(rows.length, S.ANSWER_CANCEL));
    return false;
  }

  async function rememberFolder(folder) {
    if (folder === copyFolder) return;
    copyFolder = folder;
    try {
      await persist();
    } catch (err) {
      console.error('Saving the folder for copied demos failed:', err);
    }
  }

  async function copyRows(rows, folder, inUse) {
    const report = await runCopy(rows, folder);
    if (!report) return false;
    // A folder that took none of them isn't suggested next time.
    if (report.failed.length === 0 || report.copied.length > 0) await rememberFolder(folder);
    const demoAt = new Map(rows.map((r) => [r.path, r.demo]));
    // A review the game asked for may have started since the question.
    const free = report.copied.filter(({ from }) => !inUse(from));
    // Finished copies are used however the rest went, so nothing is copied twice.
    const used = useLocalCopies(free.map(({ from, to }) => ({ demo: demoAt.get(from), from, to })));
    if (report.cancelled) {
      toast(S.cancelledToast(used), 'info');
      return false;
    }
    if (report.failed.length > 0) {
      toastToRead(S.failedToast(report.failed), 'error');
      return false;
    }
    if (free.length < report.copied.length) {
      toastToRead(S.IN_USE_SINCE, 'warning');
      return false;
    }
    if (used < rows.length) {
      toastToRead(S.QUEUE_CHANGED, 'warning');
      return false;
    }
    toast(S.copiedToast(used, folder), 'success');
    return true;
  }

  // The backend's report, or null when the copy couldn't start or didn't stop
  // in time after Cancel (both said). One that didn't stop ends by itself
  // later; its finished copies stay in the folder, for the next copy to use.
  async function runCopy(rows, folder) {
    let giveUp;
    const gaveUp = new Promise((resolve) => { giveUp = resolve; });
    let stopTimer = null;
    const progress = showProgress(rows.length, {
      onCancel: () => {
        stopTimer = setTimeout(() => giveUp(null), stopWaitMs);
        io.cancelLocalCopies().catch(() => {}); // logged by ipc_bridge.js; the copy then runs to its end
      },
    });
    const job = io.startLocalCopies({
      folder,
      demos: rows.map(({ demo, path }) => knownDemo(demo, path)),
      taken: getDemos().map((d) => d.path),
      onProgress: progress.update,
    });
    try {
      const report = await Promise.race([job, gaveUp]);
      if (!report) {
        job.catch(() => {}); // given up on; the backend logs how it ended
        toastToRead(S.STILL_STOPPING, 'warning');
      }
      return report;
    } catch (err) {
      toastToRead(S.couldNotStart(String(err)), 'error');
      return null;
    } finally {
      clearTimeout(stopTimer);
      progress.close();
    }
  }

  /** offer() for the row at `path`, for a caller that has only a highlight. */
  const offerFor = (path) => offer(getDemos().filter((d) => samePath(d.path, path)));

  /**
   * `settleMissing` (review_missing_demos.js's) and then the question, for the
   * demos the review still has: a review asks about both in one step, and
   * builds its list again when a row moved. A review the game asked for isn't
   * asked about: the user is in the game, and wouldn't see Studio's window.
   */
  const thenOffer = (settleMissing) => async (demos, { fromGame = false } = {}) => {
    const settled = await settleMissing(demos);
    if (!settled.ok || fromGame) return settled;
    const left = demos.filter((d) => getDemos().includes(d) && !settled.dropped.has(d));
    const before = left.map((d) => d.path);
    const ok = await offer(left);
    return { ...settled, ok, touched: settled.touched || left.some((d, i) => d.path !== before[i]) };
  };

  /**
   * `demosReady` (queue_split.js's captureDemosReady), Start Capture Batch's
   * check of the picked demos, and then the question. Resolves true to go on;
   * null when the question stopped the batch, so the batch doesn't blame a
   * missing demo as it does for false.
   */
  const batchReady = (demosReady) => async (options) => {
    const ready = await demosReady(options);
    if (ready !== true) return ready;
    const picked = getDemos().filter((d) => (d.streaks || []).some(isPicked));
    return (await offer(picked, { forBatch: true })) ? true : null;
  };

  return { offer, offerFor, thenOffer, batchReady };
}
