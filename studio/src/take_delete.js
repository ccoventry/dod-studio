// Delete Take (#644): the Render tab's button that sends a finished take's
// folder to the Recycle Bin, or deletes it for good when the bin wouldn't keep
// it.
//
// Measure first (the backend checks each folder really is a take and sizes
// it), confirm with the folders and the size, then move them. The backend
// refuses a take that is rendering on its own; the button is off for one
// too, so the refusal is never the first thing anyone sees. A queued take
// may go: removing its rows pulls the job from the queue, and the confirm
// says so.
//
// A take its drive's Recycle Bin wouldn't keep is deleted for good, which the
// confirm says first (#2273): Windows would ask it in a window of its own, and
// its Yes reads like a move to the bin.
//
// Takes a list throughout, so #70's multi-select can hand it several rows.
import { STRINGS } from './strings.js';
import { JOB_STATUS } from './render_jobs.js';

export const DELETE_STEP = { MEASURING: 'measuring', RECYCLING: 'recycling', DELETING: 'deleting' };

/** Marks the shared take-delete bar as Delete Take's while it runs, so take
 *  clean-up's reports leave it alone (#1684). */
export const DELETE_TAKE_OWNER = 'take-delete';

/** Take folders with a job Rendering. A take with a HUD pair is two jobs,
 *  and either one rendering keeps the take. */
export function renderingTakeFolders(jobs) {
  return new Set(
    (jobs || [])
      .filter((j) => j.take_folder && j.status === JOB_STATUS.RENDERING)
      .map((j) => j.take_folder),
  );
}

/** How many Queued jobs deleting these takes pulls from the queue. */
export function queuedJobCount(jobs, takeFolders) {
  const folders = new Set(takeFolders || []);
  return (jobs || []).filter((j) => j.status === JOB_STATUS.QUEUED && folders.has(j.take_folder)).length;
}

/** The distinct take folders, in order: two rows of one take are one take. */
export function uniqueTakeFolders(folders) {
  return [...new Set((folders || []).filter(Boolean))];
}

export function totalBytes(sizes) {
  return (sizes || []).reduce((sum, s) => sum + (Number(s.size_bytes) || 0), 0);
}

/** The takes the Recycle Bin keeps, and the ones deleted for good because it
 *  wouldn't (#2273). */
function splitByBin(sizes) {
  return {
    kept: (sizes || []).filter((s) => !s.for_good),
    gone: (sizes || []).filter((s) => s.for_good),
  };
}

/** What the confirm asks, its last line and its button, by where the takes go. */
function confirmWording(sizes, formatSize) {
  const R = STRINGS.RENDER;
  const { kept, gone } = splitByBin(sizes);
  const size = (takes) => formatSize(totalBytes(takes));
  if (gone.length === 0) {
    return {
      message: R.deleteTakeConfirmMessage(kept.length, size(kept)),
      footer: R.DELETE_TAKE_CONFIRM_FOOTER,
      confirmLabel: R.DELETE_TAKE_CONFIRM_BUTTON,
    };
  }
  return {
    message: kept.length === 0
      ? R.deleteTakeForGoodMessage(gone.length, size(gone))
      : R.deleteTakeMixedMessage(kept.length, size(kept), gone.length, size(gone)),
    footer: R.DELETE_TAKE_FOR_GOOD_FOOTER,
    confirmLabel: kept.length === 0 ? R.DELETE_TAKE_FOR_GOOD_BUTTON : R.DELETE_TAKE_MIXED_BUTTON,
  };
}

/** The confirm dialog's content for measured takes; `queued` is how many
 *  queued renders go with them, `notes` what else to know before a yes. */
export function confirmContent(sizes, formatSize, queued = 0, notes = []) {
  const wording = confirmWording(sizes, formatSize);
  const footer = [
    ...notes, ...(queued > 0 ? [STRINGS.RENDER.deleteTakeQueuedNote(queued)] : []), wording.footer,
  ].join(' ');
  return {
    title: STRINGS.RENDER.deleteTakeConfirmTitle(sizes.length),
    message: wording.message,
    details: sizes.map((s) => ({
      primary: s.take_key || s.take_folder,
      secondary: [formatSize(s.size_bytes), ...(s.for_good ? [STRINGS.RENDER.DELETE_TAKE_FOR_GOOD] : []), s.take_folder].join(' · '),
      title: s.take_folder,
    })),
    footer,
    confirmLabel: wording.confirmLabel,
    destructive: true,
  };
}

/** The toast for a finished delete: `{ message, level }`. */
export function resultToast(result, formatSize) {
  const { kept, gone } = splitByBin(result?.deleted);
  const failed = result?.failed || [];
  if (failed.length === 0) {
    const parts = [
      ...(kept.length > 0 || gone.length === 0
        ? [STRINGS.RENDER.takesDeleted(kept.length, formatSize(totalBytes(kept)))] : []),
      ...(gone.length > 0 ? [STRINGS.RENDER.takesDeletedForGood(gone.length, formatSize(totalBytes(gone)))] : []),
    ];
    return { message: parts.join(' '), level: 'success' };
  }
  return {
    message: STRINGS.RENDER.takesDeleteFailed(kept.length, gone.length, failed.length, failed[0].error),
    level: 'error',
  };
}

/** The line under the progress bar. */
export function progressLine(step, done, total) {
  if (step === DELETE_STEP.RECYCLING) return STRINGS.RENDER.deleteTakeRecycling(done, total);
  if (step === DELETE_STEP.DELETING) return STRINGS.RENDER.deleteTakeDeleting(done, total);
  return STRINGS.RENDER.deleteTakeMeasuring(done, total);
}

/**
 * The click flow. `measure`/`remove` are the IPC calls, `confirm` the themed
 * confirm, `showProgress({ step, done, total } | null)` paints the bar, and
 * `onBusyChange(busy)` lets the table turn every Delete Take off meanwhile.
 * `listen` subscribes to the backend's `take_delete_progress` events, and
 * `getJobs()` is the current snapshot, for the confirm's queued-render note.
 */
export function createTakeDelete({ measure, remove, confirm, showToast, formatSize, showProgress, onBusyChange, listen, getJobs }) {
  let running = false;

  listen?.('take_delete_progress', (event) => {
    const { step, done, total } = event?.payload || {};
    if (running && step) showProgress({ step, done, total });
  });

  function setRunning(value) {
    running = value;
    onBusyChange?.(value);
  }

  async function deleteTakes(folders, notes) {
    const takeFolders = uniqueTakeFolders(folders);
    if (running || takeFolders.length === 0) return;
    setRunning(true);
    try {
      showProgress({ step: DELETE_STEP.MEASURING, done: 0, total: takeFolders.length });
      let sizes;
      try {
        sizes = await measure(takeFolders);
      } catch (err) {
        showToast(STRINGS.RENDER.deleteTakeRefused(err), 'error', 8000);
        return;
      }
      showProgress(null);
      const content = confirmContent(sizes, formatSize, queuedJobCount(getJobs?.(), takeFolders), notes);
      const ok = await confirm(content.message, content);
      if (!ok) return;

      const forGood = splitByBin(sizes).gone.map((s) => s.take_folder);
      const step = forGood.length > 0 ? DELETE_STEP.DELETING : DELETE_STEP.RECYCLING;
      showProgress({ step, done: 0, total: takeFolders.length });
      let result;
      try {
        result = await remove(takeFolders, forGood);
      } catch (err) {
        showToast(STRINGS.RENDER.deleteTakeRefused(err), 'error', 8000);
        return;
      }
      const toast = resultToast(result, formatSize);
      showToast(toast.message, toast.level, toast.level === 'error' ? 10000 : undefined);
    } finally {
      showProgress(null);
      setRunning(false);
    }
  }

  return { deleteTakes, isRunning: () => running };
}
