// render_takes.js
// Renders the takes of a few clips, for the new look's Clips page: the same queue and
// Start as the Render tab's Scan for Takes and Start Render Batch, for these takes'
// own folders. A take whose row ended (finished, failed or cancelled), or waits since an
// earlier scan, is queued afresh: with the codec and FPS that apply now, and its clip's
// name, which a scan made while it was still being captured doesn't know. A row set
// to Skip in the list stays on Skip. Start renders every row that waits (#70), so takes
// of other clips that wait in the list are asked about first.

import {
  cancelRenderJobs, getRenderJobs, logFrontendEvent, queueRenderBatch, removeRenderJobs, resetRenderJobs, setRenderJobCodec, startQueuedRender,
} from './ipc_bridge.js';
import { JOB_STATUS } from './render_jobs.js';
import { toastRenderFailure } from './render_clear_refusals.js';
import { handOver, keepInHand, queueWhenFree } from './render_queue.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const ENDED = [JOB_STATUS.FINISHED, JOB_STATUS.ERROR, JOB_STATUS.CANCELLED];

/** How long a take counts as starting at least: the row's Cancel comes up where Render
 *  was, and the second half of a double click would press it. */
const STARTING_MS = 800;
/** What the render list's Skip box sets: the one codec chosen for a row by itself. */
const SKIP_CODEC = 'source_copy';
const ANSWER = { ALL: 'all', ONLY: 'only' };

const BACKEND = { cancelRenderJobs, getRenderJobs, queueRenderBatch, removeRenderJobs, resetRenderJobs, setRenderJobCodec, startQueuedRender };

/**
 * @param {object} deps  payloadsFor(folders, capture, takes) are the payloads that queue them, one
 *   per codec (render_scan_payload.js's, finish_clips.js's), null when a setting stops it;
 *   confirm is themedConfirm; batch says whether one is `running()` and hears of the rows
 *   this puts in it (`add(ids)`) and that it was refused (`refused()`); ipc and wait(ms)
 *   are swapped out in tests.
 * @returns {{ render: (takes: { key: string, folder: string }[], onChange?: () => void, capture?: object) => Promise<boolean>,
 *   isStarting: (key: string) => boolean }}
 *   render() is true once they are rendering; a failure is said in a toast. Two run one
 *   after the other. `onChange` runs when takes begin or stop to be isStarting(). With
 *   `capture`, how the takes were captured, they are rendered as the finish step would.
 */
export function createTakeRenders({
  payloadsFor, confirm, batch, ipc = BACKEND, wait = (ms) => new Promise((done) => { setTimeout(done, ms); }),
}) {
  const starting = new Set();
  let last = Promise.resolve();

  const jobsNow = async () => await ipc.getRenderJobs() || [];

  /** The queue's summary for all `payloads`, and the rows there were just before as
   *  `known`. Its counts are the first queue's: a Start names what happened since then. */
  async function look(payloads) {
    let known;
    const summaries = [];
    for (const payload of payloads) {
      summaries.push(await queueWhenFree(payload, {
        wait,
        queue: async (asked) => {
          if (!summaries.length) known = new Set((await jobsNow()).map((job) => job.id));
          return ipc.queueRenderBatch(asked);
        },
      }));
    }
    return {
      ...summaries[0],
      total: summaries.reduce((sum, { total }) => sum + total, 0),
      batches_ended: summaries.find((one) => one.batches_ended != null)?.batches_ended ?? null,
      known,
    };
  }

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
  async function run(takes, payloads) {
    const keys = new Set(takes.map((take) => take.key));
    const began = Date.now();
    const mine = (jobs) => jobs.filter((job) => keys.has(job.take_key));
    const isSameRow = (was, job) => was.take_key === job.take_key && was.stream === job.stream;
    // Not one a batch has rendered since the press: that is the render asked for. A row's
    // history is its own video's (the HUD's has another).
    const ended = (jobs) => mine(jobs).filter((job) => ENDED.includes(job.status)
      && !(job.history || []).some((attempt) => attempt.started_unix_ms >= began)).map((job) => job.id);
    logFrontendEvent(S.renderStartLog(takes.length));
    showToast(S.renderStartToast(takes.length), 'info');
    const endLog = (count) => logFrontendEvent(S.renderEndLog(count, Date.now() - began));

    let missing = 0;
    /** Whether any of the takes is in the list, saying so when fewer are than before. */
    const anyFound = (jobs) => {
      const now = takes.filter((take) => !jobs.some((job) => job.take_key === take.key)).length;
      if (now > missing) showToast(S.renderNotFound(now, takes.length), 'warning', 8000);
      missing = now;
      if (now === takes.length) endLog(0);
      return now < takes.length;
    };
    /** The question was answered no: what the look added goes again. */
    const callOff = async () => {
      const added = mine(await jobsNow()).filter((job) => job.status === JOB_STATUS.QUEUED
        && !known.has(job.id) && !waited.has(job.take_key));
      if (added.length) await ipc.removeRenderJobs(added.map((job) => job.id));
      logFrontendEvent(S.RENDER_CALLED_OFF_LOG);
      return false;
    };

    /** Puts the new rows of those that were on Skip back on it. One that can't be skipped
     *  any more is rendered with the rest. */
    const skipAgain = async (rows) => {
      if (!rows.length) return;
      const now = mine(await jobsNow()).filter((job) => job.status === JOB_STATUS.QUEUED
        && rows.some((was) => isSameRow(was, job)));
      await Promise.all(now.map((job) => ipc.setRenderJobCodec(job.id, SKIP_CODEC).catch((err) => {
        logFrontendEvent(S.skipLostLog(job.take_key, err));
        showToast(S.SKIP_LOST, 'warning', 8000);
      })));
    };

    let queued = await look(payloads);
    const { known } = queued;
    /** The takes that waited before this, whose rows stay if it is called off. */
    const waited = new Set();
    // A row stays in the list while its folder is there, whatever is left in it.
    if (!anyFound(queued.total ? await jobsNow() : [])) return false;
    const others = createOthers(keys);
    let jobs = await others.settle();
    if (!jobs) return callOff();

    // A row found again keeps its codec, FPS and name; a new one takes the payload's. One
    // rendered before comes back into the list as Finished. A batch that runs has those
    // that wait in hand.
    const old = batch.running() ? [] : mine(jobs).filter((job) => job.status === JOB_STATUS.QUEUED
      && known.has(job.id));
    const skipped = old.filter((job) => job.codec_id === SKIP_CODEC);
    old.forEach((job) => waited.add(job.take_key));
    const again = [...ended(jobs), ...old.map((job) => job.id)];
    if (again.length) {
      await ipc.removeRenderJobs(again);
      queued = await look(payloads);
      // A scan may have added others meanwhile.
      if (!anyFound(await jobsNow())) return false;
      jobs = await others.settle();
      if (!jobs) {
        // One with a video came back as Finished, though it waited.
        const back = ended((await jobsNow()).filter((job) => old.some((was) => isSameRow(was, job))));
        if (back.length) await ipc.resetRenderJobs(back);
        await skipAgain(skipped);
        return callOff();
      }
    }
    const leftOut = others.answered(jobs, ANSWER.ONLY);
    if (leftOut.length) await ipc.cancelRenderJobs(leftOut);
    const reset = ended(jobs);
    if (reset.length) await ipc.resetRenderJobs(reset);
    // Only once all of them are Queued: the backend takes it for no other row.
    await skipAgain(skipped);
    const waiting = mine(jobs).filter((job) => job.status === JOB_STATUS.QUEUED).map((job) => job.id);
    endLog(takes.length - missing);
    const toStart = [...reset, ...waiting, ...others.answered(jobs, ANSWER.ALL)];
    // A batch that ran has them already.
    if (!toStart.length) return true;
    batch.add(toStart);
    try {
      // As Render While Capturing hands a take over: a batch that already runs takes them.
      await handOver(queued, ipc.startQueuedRender);
    } catch (err) {
      batch.refused();
      throw err;
    }
    return true;
  }

  async function render(asked, onChange = () => {}, capture = null) {
    const takes = asked.filter((take) => !starting.has(take.key));
    if (!takes.length) return false;
    const payloads = payloadsFor(takes.map((take) => take.folder), capture, takes);
    if (!payloads) return false;
    // As Start Render Batch: the renderer has nowhere to write.
    if (payloads.some((payload) => !payload.export_directories.length)) {
      showToast(STRINGS.RENDER.START_RENDER_NO_EXPORT_DIR_TITLE, 'error', 8000);
      return false;
    }
    takes.forEach((take) => starting.add(take.key));
    onChange();
    const shortest = wait(STARTING_MS);
    const mine = keepInHand(() => last.then(() => run(takes, payloads))).catch((err) => {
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
