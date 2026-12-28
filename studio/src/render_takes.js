// render_takes.js
// Renders the takes of a few clips, for the new look's Clips page: the same queue and
// Start as the Render tab's Scan for Takes and Start Render Batch, for these takes'
// own folders. A take whose row ended (finished, failed or cancelled) is queued afresh
// with the codec and FPS Settings has now; one that waits keeps what its row has. Start
// renders every row that waits (#70), so takes of other clips that wait in the list are
// asked about first.

import {
  cancelRenderJobs, getRenderJobs, logFrontendEvent, queueRenderBatch, removeRenderJobs, resetRenderJobs, startQueuedRender,
} from './ipc_bridge.js';
import { JOB_STATUS } from './render_jobs.js';
import { toastRenderFailure } from './render_clear_refusals.js';
import { scanBusy } from './render_scan_summary.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const ENDED = [JOB_STATUS.FINISHED, JOB_STATUS.ERROR, JOB_STATUS.CANCELLED];

/** How long a take counts as starting at least: the row's Cancel comes up where Render
 *  was, and the second half of a double click would press it. */
const STARTING_MS = 800;
/** Another scan holds the queue for a moment, as Render While Capturing waits for it. */
const SCAN_RETRY_MS = 500;
const SCAN_RETRIES = 20;

const ANSWER = { ALL: 'all', ONLY: 'only' };

const BACKEND = { cancelRenderJobs, getRenderJobs, queueRenderBatch, removeRenderJobs, resetRenderJobs, startQueuedRender };

/**
 * @param {object} deps  payloadFor(folders) is render_scan_payload.js's, null when a
 *   setting stops it; confirm is themedConfirm; batch says whether one is `running()` and
 *   hears of the rows this puts in it (`add(ids)`) and that it was refused (`refused()`);
 *   ipc and wait(ms) are swapped out in tests.
 * @returns {{ render: (takes: { key: string, folder: string }[], onChange?: () => void) => Promise<boolean>,
 *   isStarting: (key: string) => boolean }}
 *   render() is true once they are rendering; a failure is said in a toast. Two run one
 *   after the other. `onChange` runs when takes begin or stop to be isStarting().
 */
export function createTakeRenders({
  payloadFor, confirm, batch, ipc = BACKEND, wait = (ms) => new Promise((done) => { setTimeout(done, ms); }),
}) {
  const starting = new Set();
  let last = Promise.resolve();

  const jobsNow = async () => await ipc.getRenderJobs() || [];

  /** Takes of other clips waiting with no batch running would start too: the answer says
   *  whether they may, or are cancelled first. False when the render is called off. */
  async function settleOthers(jobs, keys) {
    const others = jobs.filter((job) => job.status === JOB_STATUS.QUEUED && !keys.has(job.take_key));
    if (!others.length || batch.running() || jobs.some((job) => job.status === JOB_STATUS.RENDERING)) return true;
    const waiting = new Set(others.map((job) => job.take_folder)).size;
    const answer = await confirm(S.othersWaiting(waiting), {
      title: S.OTHERS_WAITING_TITLE,
      footer: S.othersWaitingFooter(waiting),
      choices: [
        { id: ANSWER.ONLY, label: S.renderOnly(keys.size), primary: true },
        { id: ANSWER.ALL, label: S.renderAll(keys.size + waiting) },
      ],
      replacedAnswer: false,
    });
    if (answer === ANSWER.ONLY) await ipc.cancelRenderJobs(others.map((job) => job.id));
    return !!answer;
  }

  /** queue_render_batch, once no other scan holds it. */
  async function queue(payload) {
    for (let attempt = 0; ; attempt += 1) {
      try {
        return await ipc.queueRenderBatch(payload);
      } catch (err) {
        if (!scanBusy(err) || attempt >= SCAN_RETRIES) throw err;
        await wait(SCAN_RETRY_MS);
      }
    }
  }

  async function run(takes, payload) {
    const keys = new Set(takes.map((take) => take.key));
    const ofThem = (jobs, statuses) => jobs.filter((job) => keys.has(job.take_key) && statuses.includes(job.status)).map((job) => job.id);
    const began = Date.now();
    const before = await jobsNow();
    if (!await settleOthers(before, keys)) return false;
    logFrontendEvent(S.renderStartLog(takes.length));
    showToast(S.renderStartToast(takes.length), 'info');
    // A row found again keeps its codec and FPS; a new one takes the payload's.
    const ended = ofThem(before, ENDED);
    if (ended.length) await ipc.removeRenderJobs(ended);
    const queued = await queue(payload);
    const jobs = await jobsNow();
    const found = takes.filter((take) => jobs.some((job) => job.take_key === take.key)).length;
    if (found < takes.length) showToast(S.renderNotFound(takes.length - found, takes.length), 'warning', 8000);
    if (found) {
      // A take rendered before comes back into the list as Finished.
      const again = ofThem(jobs, ENDED);
      if (again.length) await ipc.resetRenderJobs(again);
      batch.add(ofThem(jobs, [...ENDED, JOB_STATUS.QUEUED]));
      // As Render While Capturing hands a take over: a batch that already runs takes them.
      try {
        await ipc.startQueuedRender({
          handoff: true, clearsSeen: queued.clears, endsSeen: queued.batches_ended, cancelsSeen: queued.cancels,
        });
      } catch (err) {
        batch.refused();
        throw err;
      }
    }
    logFrontendEvent(S.renderEndLog(found, Date.now() - began));
    return found > 0;
  }

  async function render(asked, onChange = () => {}) {
    const takes = asked.filter((take) => !starting.has(take.key));
    if (!takes.length) return false;
    const payload = payloadFor(takes.map((take) => take.folder));
    if (!payload) return false;
    // As Start Render Batch: the renderer has nowhere to write.
    if (!payload.export_directories.length) {
      showToast(STRINGS.RENDER.START_RENDER_NO_EXPORT_DIR_TITLE, 'error', 8000);
      return false;
    }
    takes.forEach((take) => starting.add(take.key));
    onChange();
    const shortest = wait(STARTING_MS);
    const mine = last.then(() => run(takes, payload)).catch((err) => {
      logFrontendEvent(S.renderFailedLog(err));
      toastRenderFailure(showToast, err, STRINGS.RENDER.renderBatchError);
      return false;
    });
    last = mine;
    const started = await mine;
    if (started) await shortest;
    takes.forEach((take) => starting.delete(take.key));
    onChange();
    return started;
  }

  return { render, isStarting: (key) => starting.has(key) };
}
