// render_queue.js
// The two steps of a render that Studio queues by itself, beside the Render tab's own Scan
// for Takes and Start Render Batch: "When a batch finishes" (finish_clips.js), Render
// While Capturing (render_while_capturing.js) and the new look's Clips page
// (render_takes.js). One scan can run at a time, so each waits for the other's; and while
// a Start is on its way, or the Clips page is about to make one, others know that what
// waits in the list is taken care of.

import { queueRenderBatch, startQueuedRender } from './ipc_bridge.js';

/** How long to leave a scan that holds the queue before trying again. */
export const SCAN_RETRY_MS = 500;
const SCAN_RETRIES = 20;

export const pause = (ms) => new Promise((done) => { setTimeout(done, ms); });

/** Whether an error from `queue_render_batch` means another scan holds it. */
export function scanBusy(err) {
  return /scan for takes is already running/i.test(String(err?.message || err || ''));
}

/** queue_render_batch's summary for `payload`, once no other scan holds it. Any other
 *  refusal, or a scan that goes on too long, is thrown. */
export async function queueWhenFree(payload, { queue = queueRenderBatch, wait = pause, retries = SCAN_RETRIES } = {}) {
  for (let attempt = 0; ; attempt += 1) {
    try {
      return await queue(payload);
    } catch (err) {
      if (!scanBusy(err) || attempt >= retries) throw err;
      await wait(SCAN_RETRY_MS);
    }
  }
}

let starting = 0;
let inHand = 0;
const watchers = new Set();

/** Whether a Start is on its way: it may first delete finished takes to make room, and
 *  no row renders until then. */
export const isRenderStarting = () => starting > 0;

/** Whether somebody is about to start takes that are in the list, or is starting them. */
export const isRenderInHand = () => starting > 0 || inHand > 0;

/** Runs `watcher` when either answer may have changed; returns what stops it. */
export function watchRenderStarts(watcher) {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

const tellWatchers = () => watchers.forEach((watcher) => watcher());

/** Does `work`, which ends in a Start, with isRenderInHand() true from now on. */
export async function keepInHand(work) {
  inHand += 1;
  try {
    return await work();
  } finally {
    inHand -= 1;
    tellWatchers();
  }
}

/** start_queued_render with ipc_bridge.js's `options`. */
export async function startRenders(options, start = startQueuedRender) {
  starting += 1;
  tellWatchers();
  try {
    return await start(options);
  } finally {
    starting -= 1;
    tellWatchers();
  }
}

/** startRenders for the takes `queued` (queue_render_batch's summary) is about: a batch
 *  that already runs, or ran and ended since, may have taken them. */
export const handOver = (queued, start) => startRenders({
  handoff: true, clearsSeen: queued?.clears, endsSeen: queued?.batches_ended, cancelsSeen: queued?.cancels,
}, start);
