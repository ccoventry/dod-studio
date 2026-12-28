// render_queue.js
// The two steps of a render that Studio queues by itself, beside the Render tab's own Scan
// for Takes and Start Render Batch: "When a batch finishes" (finish_clips.js), Render
// While Capturing (render_while_capturing.js) and the new look's Clips page
// (render_takes.js). One scan can run at a time, so each waits for the other's; and while
// a Start is on its way, others know that what waits in the list is taken care of.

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
const watchers = new Set();

/** Whether a Start is on its way: it may first delete finished takes to make room, and
 *  no row renders until then. */
export const isRenderStarting = () => starting > 0;

/** Runs `watcher` when isRenderStarting() may have changed; returns what stops it. */
export function watchRenderStarts(watcher) {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

function count(by) {
  starting += by;
  watchers.forEach((watcher) => watcher());
}

/** start_queued_render with ipc_bridge.js's `options`. */
export async function startRenders(options, start = startQueuedRender) {
  count(1);
  try {
    return await start(options);
  } finally {
    count(-1);
  }
}
