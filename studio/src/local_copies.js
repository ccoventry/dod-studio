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
// The row moves only once its copy is whole. The original is never touched.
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
import { defaultCandidates, pickPath } from './pick_path.js';
import { pathKey, samePath } from './path_display.js';
import { showToast } from './toast.js';
import { toastReadMs } from './toast_time.js';
import { STRINGS } from './strings.js';

// The folder the last copies went to (settings' `local_copy_folder`); '' until
// the first.
let copyFolder = '';

export function getLocalCopyFolder() {
  return copyFolder;
}

export function setLocalCopyFolder(folder) {
  copyFolder = typeof folder === 'string' ? folder : '';
}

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
 *   folder suggested first; persist() saves the settings. `io`, `ask`,
 *   `showProgress` and `toast` are for tests.
 * @returns {{ offer, offerFor, thenOffer, batchReady }}
 */
export function createLocalCopies({
  getDemos, useLocalCopies, getGame, persist = async () => {},
  io = { demosOnGoogleDrive, localCopyRoom, startLocalCopies, cancelLocalCopies },
  ask = askLocalCopies, showProgress = showCopyProgress, toast = showToast, log = logFrontendEvent,
}) {
  const S = STRINGS.LOCAL_COPIES;
  // The paths answered with "Play from Drive anyway".
  const playedFromDrive = new Set();
  const toastToRead = (text, type) => toast(text, type, toastReadMs(text));

  // The rows of `demos` to ask about, `[{ demo, path, bytes }]`.
  async function rowsOnDrive(demos) {
    const askable = demos.filter((d) => !d.missing && !playedFromDrive.has(pathKey(d.path)));
    if (askable.length === 0) return [];
    const byPath = new Map(askable.map((demo) => [demo.path, demo]));
    const onDrive = await io.demosOnGoogleDrive([...byPath.keys()]);
    return (onDrive || []).map(({ path, bytes }) => ({ demo: byPath.get(path), path, bytes }));
  }

  /**
   * Asks about those of `demos` (rows) that are on Google Drive and copies
   * them if the user says so. Resolves whether to go on: true when there was
   * nothing to ask, every demo has its copy or they play from Drive; false
   * when it was cancelled or a demo couldn't be copied, which has been said.
   */
  async function offer(demos) {
    const rows = await rowsOnDrive(demos);
    if (rows.length === 0) return true;
    const paths = rows.map((r) => r.path);
    const { answer, folder } = await ask({
      demos: rows,
      folder: copyFolder || defaultCandidates('demos', getGame())[0] || '',
      roomOf: (candidate) => io.localCopyRoom(candidate, paths),
      pickFolder: pickCopyFolder,
    });
    if (answer === ANSWER.COPY) {
      log(S.askedLog(rows.length, S.ANSWER_COPY));
      return copyRows(rows, folder);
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

  async function copyRows(rows, folder) {
    await rememberFolder(folder);
    const report = await runCopy(rows, folder);
    if (!report) return false;
    const demoAt = new Map(rows.map((r) => [r.path, r.demo]));
    // Finished copies are used however the rest went, so nothing is copied twice.
    const used = useLocalCopies(report.copied.map(({ from, to }) => ({ demo: demoAt.get(from), from, to })));
    if (report.cancelled) {
      toast(S.cancelledToast(used), 'info');
      return false;
    }
    if (report.failed.length > 0) {
      toastToRead(S.failedToast(report.failed), 'error');
      return false;
    }
    if (used < rows.length) {
      toastToRead(S.QUEUE_CHANGED, 'warning');
      return false;
    }
    toast(S.copiedToast(used, folder), 'success');
    return true;
  }

  // The backend's report, or null when the copy couldn't start (said).
  async function runCopy(rows, folder) {
    const progress = showProgress(rows.length, {
      onCancel: () => io.cancelLocalCopies().catch(() => {}), // logged by ipc_bridge.js; the copy then runs to its end
    });
    try {
      return await io.startLocalCopies({
        folder,
        demos: rows.map(({ demo, path }) => ({ path, file_key: demo.file_key || '' })),
        taken: getDemos().map((d) => d.path),
        onProgress: progress.update,
      });
    } catch (err) {
      toastToRead(S.couldNotStart(String(err)), 'error');
      return null;
    } finally {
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
   * null when the question stopped the batch, which has been said, so the
   * batch doesn't blame a missing demo as it does for false.
   */
  const batchReady = (demosReady) => async (options) => {
    const ready = await demosReady(options);
    if (ready !== true) return ready;
    const picked = getDemos().filter((d) => (d.streaks || []).some((s) => s.selected === true));
    return (await offer(picked)) ? true : null;
  };

  return { offer, offerFor, thenOffer, batchReady };
}
