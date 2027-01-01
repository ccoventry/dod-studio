// clip_relink.js
//
// The Render tab's "Find Moved Videos" button (#1442): finds the loaded
// project's rendered videos by the DoD Studio tag on each (in the file, its
// NTFS stream, or size + fingerprint) in the render export folders, and
// points the project at their new place. When some are still not found, the
// toast offers a folder to look in, and the list of them (#1866): where each
// was last, and a tick to forget the ones deleted on purpose (the toast that
// says so has an Undo). The scan and its activity-log lines are the
// backend's (`relink_rendered_clips`); this runs it, shows its progress and
// writes what it found into the project's record.

import { listen } from '@tauri-apps/api/event';
import { relinkRenderedClips, cancelRelinkRenderedClips, logFrontendEvent } from './ipc_bridge.js';
import { pickPath, isPickingPath } from './pick_path.js';
import { showToast } from './toast.js';
import { toastReadMs } from './toast_time.js';
import { STRINGS } from './strings.js';
import { showBar, hideBar } from './progress_view.js';
import { projectRenderedVideos, forgetRender, unforgetRender } from './take_renders.js';
import { askMovedDemos } from './moved_demos_dialog.js';
import { isAnyDialogOpen } from './themed_confirm.js';
import {
  clipsToFind, applyRelinkReport, relinkProgressView, relinkAppliedLine, relinkResultSummary,
  videosNotFound, notFoundEntry, notFoundDrives,
} from './clip_relink_logic.js';

/** How long the result toast stays when it offers a folder to look in. */
const PICK_TOAST_MS = 10000;

/** How often the list waits to see whether another dialog has closed. */
const DIALOG_POLL_MS = 200;

/** Draws the scan's bar and line; a page without them (a test) shows nothing. */
function createRelinkProgress(doc = globalThis.document) {
  const bar = () => doc?.querySelector('#find-moved-progress');
  const line = () => doc?.querySelector('#find-moved-status');
  return {
    show(view) {
      showBar(bar(), view);
      const text = line();
      if (text) text.textContent = view.text;
    },
    hide() {
      hideBar(bar());
      const text = line();
      if (text) text.textContent = '';
    },
  };
}

const defaultIo = {
  listen,
  relink: relinkRenderedClips,
  cancel: cancelRelinkRenderedClips,
  pickFolder: () => pickPath({
    field: 'render.find_moved_videos',
    directory: true,
    multiple: false,
    title: STRINGS.RENDER.FIND_MOVED_PICK_TITLE,
  }).catch((err) => {
    console.error('Folder dialog failed:', err);
    return null;
  }),
  log: logFrontendEvent,
  toast: showToast,
  ask: askMovedDemos,
  isDialogOpen: () => isAnyDialogOpen() || isPickingPath(),
  wait: (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }),
  progress: createRelinkProgress(),
};

/**
 * @param {object} app  `getTakeIndex()` the open project's take index,
 *   `markDirty()` to mark the project unsaved, `onBusy(busy)` told when a
 *   scan starts and ends (the button greys out for a scan the toast started
 *   too). `io` swaps the backend, the dialogs (and `isDialogOpen`, `wait`
 *   for waiting on another one), the log, the toasts and the bar out in
 *   tests.
 * @returns {{ run: (extraFolder?: string|null) => Promise<object|null>,
 *   pickAndRun: () => Promise<object|null>, cancel: () => void }}  `run` and
 *   `pickAndRun` resolve to `applyRelinkReport`'s counts, or null when
 *   nothing ran.
 */
export function createClipRelink({ getTakeIndex, markDirty, onBusy = () => {}, io = defaultIo }) {
  let busy = false;
  // Counts the scans, so a result toast's list knows a later scan has run
  // (its list is then out of date).
  let scans = 0;
  // The last result toast, taken down when the next scan starts: it stays
  // until closed while it offers the list.
  let resultToast = null;

  /** Scans the export folders and `extraFolder`, and updates the project. */
  async function run(extraFolder = null) {
    if (busy) return null;
    busy = true;
    onBusy(true);
    let unlisten = null;
    try {
      const takeIndex = getTakeIndex() || {};
      const videos = projectRenderedVideos(takeIndex);
      scans += 1;
      resultToast?.remove?.();
      resultToast = null;
      if (videos.length === 0) {
        io.toast(STRINGS.RENDER.findMovedNone, 'info');
        return null;
      }
      io.progress?.show(relinkProgressView({ step: 'tagging', done: 0, total: videos.length }));
      unlisten = await Promise.resolve(io.listen('clip_relink_progress', (event) => {
        io.progress?.show(relinkProgressView(event.payload));
      })).catch((err) => {
        console.error('Failed to register clip_relink_progress listener:', err);
        return null;
      });
      let report;
      try {
        report = await io.relink(clipsToFind(videos), extraFolder);
      } catch (err) {
        io.toast(STRINGS.RENDER.findMovedFailed(err), 'error');
        return null;
      }
      // Another project opened meanwhile: this answer is not its.
      if (getTakeIndex() !== takeIndex) return null;
      const counts = applyRelinkReport(takeIndex, videos, report);
      io.log(relinkAppliedLine(counts, videos.length));
      if (counts.changed > 0) markDirty();
      showResult(relinkResultSummary(counts, videos.length, report), videosNotFound(videos, report), takeIndex, scans);
      return counts;
    } finally {
      if (typeof unlisten === 'function') unlisten();
      io.progress?.hide();
      busy = false;
      onBusy(false);
    }
  }

  /** The result toast of scan number `scan`; with videos still not found
   *  (`missing`, videos of `takeIndex`), it offers their list and a folder,
   *  and stays until closed, since the list is reached only from it. */
  function showResult(summary, missing, takeIndex, scan) {
    const text = STRINGS.RENDER.findMovedDone(summary);
    if (summary.cancelled || summary.notFound === 0) {
      io.toast(text, summary.cancelled ? 'info' : 'success');
      return;
    }
    resultToast = io.toast(text, 'info', Math.max(PICK_TOAST_MS, toastReadMs(text)), {
      sticky: missing.length > 0,
      actions: [
        {
          label: STRINGS.RENDER.FIND_MOVED_SHOW_ACTION,
          onClick: () => showNotFound(missing, takeIndex, scan)
            .catch((err) => console.error('The list of videos still not found failed:', err)),
        },
        { label: STRINGS.RENDER.FIND_MOVED_PICK_ACTION, onClick: () => { pickAndRun(); } },
      ],
    }) || null;
  }

  /** Whether `takeIndex`'s project is no longer the open one (a toast
   *  that stays can outlive it). Says so, with `message`, when it isn't. */
  function projectClosed(takeIndex, message) {
    if (getTakeIndex() === takeIndex) return false;
    io.toast(message, 'info');
    return true;
  }

  /** Whether scan `scan`'s list can't be used now: a scan is running, or a
   *  later one ran. Says so when it can't. */
  function listOutOfDate(scan) {
    if (busy) io.toast(STRINGS.RENDER.FIND_MOVED_LIST_BUSY, 'info');
    else if (scan !== scans) io.toast(STRINGS.RENDER.FIND_MOVED_LIST_STALE, 'info');
    else return false;
    return true;
  }

  /**
   * Lists `missing` (videos of `takeIndex` that scan `scan` didn't find),
   * none ticked, and forgets the ticked ones (`forgetRender`), marking the
   * project unsaved; the toast that says so offers Undo. Waits for another
   * open dialog to close first (closing it here would answer it). Resolves
   * to how many were forgotten; none when the list was closed, its project
   * is no longer open (the toast says so), or another scan ran or is
   * running.
   */
  async function showNotFound(missing, takeIndex, scan) {
    const R = STRINGS.RENDER;
    if (missing.length === 0 || projectClosed(takeIndex, R.FIND_MOVED_LIST_CLOSED)) return 0;
    if (listOutOfDate(scan)) return 0;
    while (io.isDialogOpen()) {
      await io.wait(DIALOG_POLL_MS);
      if (projectClosed(takeIndex, R.FIND_MOVED_LIST_CLOSED) || listOutOfDate(scan)) return 0;
    }
    const chosen = await io.ask(missing.map(notFoundEntry), {
      title: R.FIND_MOVED_MISSING_TITLE,
      message: R.findMovedMissingMessage(missing.length, notFoundDrives(missing)),
      cancelLabel: R.FIND_MOVED_MISSING_CLOSE,
      useLabel: R.findMovedForgetLabel,
      tickedAtStart: false,
      // The toast's button that opened the list is gone by the time it closes
      // (#2420). It can be pressed from any tab: away from the Render tab its
      // button is hidden, and the open tab's own takes the focus.
      returnTo: () => ['#find-moved-videos-btn', '.nav-tab-btn.active']
        .map((selector) => globalThis.document?.querySelector(selector)),
    });
    // Another project opened while the list was up: these are not its videos.
    if (getTakeIndex() !== takeIndex) return 0;
    const forgotten = (chosen || [])
      .map((i) => missing[i])
      .filter((video) => video && forgetRender(takeIndex, video.takeKey, video));
    io.log(R.findMovedForgetLog(forgotten.length, missing.length));
    if (forgotten.length > 0) {
      markDirty();
      const text = R.findMovedForgotten(forgotten.length);
      io.toast(text, 'success', toastReadMs(text), {
        action: { label: R.FIND_MOVED_UNDO_ACTION, onClick: () => { undoForget(forgotten, takeIndex); } },
      });
    }
    return forgotten.length;
  }

  /** The forget toast's Undo: lists `forgotten` (videos of `takeIndex`)
   *  again and marks the project unsaved. Returns how many came back; none,
   *  saying so, once another project is open. */
  function undoForget(forgotten, takeIndex) {
    if (projectClosed(takeIndex, STRINGS.RENDER.FIND_MOVED_UNDO_CLOSED)) return 0;
    const back = forgotten.filter((video) => unforgetRender(takeIndex, video.takeKey, video)).length;
    io.log(STRINGS.RENDER.findMovedUnforgetLog(back));
    if (back > 0) {
      markDirty();
      io.toast(STRINGS.RENDER.findMovedUnforgotten(back), 'success');
    }
    return back;
  }

  /** Asks for a folder, then scans it with the export folders. */
  async function pickAndRun() {
    const folder = await io.pickFolder();
    if (!folder || Array.isArray(folder)) return null;
    return run(folder);
  }

  /** Stops the running scan at its next clip or file; it still reports
   *  what it found. */
  function cancel() {
    if (busy) Promise.resolve(io.cancel()).catch((err) => console.error('Cancel failed:', err));
  }

  return { run, pickAndRun, cancel };
}

/** Wires the button; the options are `createClipRelink`'s. */
export function startClipRelink(options) {
  const button = document.querySelector('#find-moved-videos-btn');
  const cancelButton = document.querySelector('#find-moved-cancel-btn');
  const relink = createClipRelink({
    ...options,
    onBusy: (busy) => {
      if (button) button.disabled = busy;
      if (cancelButton) cancelButton.hidden = !busy;
    },
  });
  cancelButton?.addEventListener('click', () => relink.cancel());
  button?.addEventListener('click', () => {
    relink.run().catch((err) => {
      console.error('Find Moved Videos failed:', err);
      showToast(STRINGS.RENDER.findMovedFailed(err), 'error');
    });
  });
  return relink;
}
