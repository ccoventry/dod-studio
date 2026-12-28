// render_takes.js
// Renders the takes of a few clips, for the new look's Clips page: the same queue and
// Start as the Render tab's Scan for Takes and Start Render Batch, for these takes'
// own folders. A take that is in the list already is queued again if it finished, failed
// or was cancelled, as its Retry does.

import { getRenderJobs, queueRenderBatch, resetRenderJobs, startQueuedRender, logFrontendEvent } from './ipc_bridge.js';
import { JOB_STATUS } from './render_jobs.js';
import { toastRenderFailure } from './render_clear_refusals.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const ENDED = [JOB_STATUS.FINISHED, JOB_STATUS.ERROR, JOB_STATUS.CANCELLED];

/** The rows of `jobs` for the takes `keys` that a render has to put back in the queue. */
function endedJobs(jobs, keys) {
  const wanted = new Set(keys);
  return jobs.filter((job) => wanted.has(job.take_key) && ENDED.includes(job.status));
}

/**
 * @param {object} deps  payloadFor(folders) is render_scan_payload.js's, null when a
 *   setting stops it; ipc swaps the backend's calls out in tests.
 * @returns {(takes: { key: string, folder: string }[]) => Promise<boolean>}  true once
 *   they are rendering; a failure is said in a toast.
 */
export function createTakeRenders({ payloadFor, ipc = { getRenderJobs, queueRenderBatch, resetRenderJobs, startQueuedRender } }) {
  return async function renderTakes(takes) {
    const payload = payloadFor(takes.map((take) => take.folder));
    if (!payload) return false;
    // As Start Render Batch: the renderer has nowhere to write.
    if (!payload.export_directories.length) {
      showToast(STRINGS.RENDER.START_RENDER_NO_EXPORT_DIR_TITLE, 'error', 8000);
      return false;
    }
    const S = STRINGS.CLIPS_PAGE;
    logFrontendEvent(S.renderStartLog(takes.length));
    showToast(S.renderStartToast(takes.length), 'info');
    const started = Date.now();
    try {
      const queued = await ipc.queueRenderBatch(payload);
      if (!queued?.total) {
        showToast(S.renderNoneFound(takes.length), 'warning', 8000);
        logFrontendEvent(S.renderEndLog(0, Date.now() - started));
        return false;
      }
      const again = endedJobs(await ipc.getRenderJobs() || [], takes.map((take) => take.key));
      if (again.length) await ipc.resetRenderJobs(again.map((job) => job.id));
      // As Render while capturing hands a take over: a batch that already runs takes them.
      await ipc.startQueuedRender({
        handoff: true, clearsSeen: queued.clears, endsSeen: queued.batches_ended, cancelsSeen: queued.cancels,
      });
      logFrontendEvent(S.renderEndLog(queued.total, Date.now() - started));
      return true;
    } catch (err) {
      logFrontendEvent(S.renderFailedLog(err));
      toastRenderFailure(showToast, err, STRINGS.RENDER.renderBatchError);
      return false;
    }
  };
}
