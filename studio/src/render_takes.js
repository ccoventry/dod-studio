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
import { queueWhenFree, startRenders } from './render_queue.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const ENDED = [JOB_STATUS.FINISHED, JOB_STATUS.ERROR, JOB_STATUS.CANCELLED];

/** How long a take counts as starting at least: the row's Cancel comes up where Render
 *  was, and the second half of a double click would press it. */
const STARTING_MS = 800;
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
  const look = (payload) => queueWhenFree(payload, { queue: ipc.queueRenderBatch, wait });

  /**
   * The question about takes of other clips that wait with nothing running, since Start
   * renders them too. `settle()` asks until none waits that wasn't asked about, and gives
   * the list as it is then, or null once the render is called off. `answered(jobs, was)`:
   * the others' rows when that `was` the answer. Neither touches what a batch that runs has in hand.
   */
  function createOthers(keys) {
    let answer = null;
    const asked = new Set();
    const waiting = (jobs) => {
      if (batch.running() || jobs.some((job) => job.status === JOB_STATUS.RENDERING)) return [];
      return jobs.filter((job) => job.status === JOB_STATUS.QUEUED && !keys.has(job.take_key));
    };
    async function settle() {
      const jobs = await jobsNow();
      const others = waiting(jobs);
      if (answer === ANSWER.ONLY || others.every((job) => asked.has(job.id))) return jobs;
      others.forEach((job) => asked.add(job.id));
      const count = new Set(others.map((job) => job.take_folder)).size;
      answer = await confirm(S.othersWaiting(count), {
        title: S.OTHERS_WAITING_TITLE,
        footer: S.othersWaitingFooter(count),
        choices: [
          { id: ANSWER.ONLY, label: S.renderOnly(keys.size), primary: true },
          { id: ANSWER.ALL, label: S.renderAll(keys.size + count) },
        ],
        replacedAnswer: false,
      });
      return answer ? settle() : null;
    }
    return { settle, answered: (jobs, was) => (answer === was ? waiting(jobs).map((job) => job.id) : []) };
  }

  /** Looks for the takes and starts them. Nothing in the list is changed but what the
   *  look adds until it is known that they are there and may start. */
  async function run(takes, payload) {
    const keys = new Set(takes.map((take) => take.key));
    const began = Date.now();
    // Not one a batch has rendered since the press: that is the render asked for.
    const ended = (jobs) => jobs.filter((job) => keys.has(job.take_key) && ENDED.includes(job.status)
      && !(job.history || []).some((attempt) => attempt.started_unix_ms >= began)).map((job) => job.id);
    logFrontendEvent(S.renderStartLog(takes.length));
    showToast(S.renderStartToast(takes.length), 'info');
    const endLog = (count) => logFrontendEvent(S.renderEndLog(count, Date.now() - began));

    let queued = await look(payload);
    const listed = await jobsNow();
    const found = takes.filter((take) => listed.some((job) => job.take_key === take.key)).length;
    if (found < takes.length) showToast(S.renderNotFound(takes.length - found, takes.length), 'warning', 8000);
    if (!found) {
      endLog(0);
      return false;
    }
    const others = createOthers(keys);
    let jobs = await others.settle();
    if (!jobs) return false;

    // A row found again keeps its codec and FPS; a new one takes the payload's. One
    // rendered before comes back into the list as Finished.
    const again = ended(jobs);
    if (again.length) {
      await ipc.removeRenderJobs(again);
      queued = await look(payload);
      // A scan may have added others meanwhile.
      jobs = await others.settle();
      if (!jobs) return false;
    }
    const leftOut = others.answered(jobs, ANSWER.ONLY);
    if (leftOut.length) await ipc.cancelRenderJobs(leftOut);
    const reset = ended(jobs);
    if (reset.length) await ipc.resetRenderJobs(reset);
    const waiting = jobs.filter((job) => keys.has(job.take_key) && job.status === JOB_STATUS.QUEUED).map((job) => job.id);
    endLog(found);
    const toStart = [...reset, ...waiting, ...others.answered(jobs, ANSWER.ALL)];
    // A batch that ran has them already.
    if (!toStart.length) return true;
    batch.add(toStart);
    try {
      // As Render While Capturing hands a take over: a batch that already runs takes them.
      await startRenders({
        handoff: true, clearsSeen: queued.clears, endsSeen: queued.batches_ended, cancelsSeen: queued.cancels,
      }, ipc.startQueuedRender);
    } catch (err) {
      batch.refused();
      throw err;
    }
    return true;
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
