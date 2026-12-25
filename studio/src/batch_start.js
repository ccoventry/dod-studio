// batch_start.js
// A batch's start, for the Capture page's lines that clear when the next
// batch starts (#2388): the kill-feed layout warning, the skipped demos, the
// OBS drop rate and the freeze warning. `capture_status` comes often while a
// batch runs; the start is the one status that says a batch runs after one
// that said none did.

/** Calls `onStart` once per batch start, on `capture_status`'s change from
 *  not running to running (a repeated `running: true` is no new start), and
 *  `onIdle` on every status that says no batch runs (the end of one, or a
 *  status before any). Returns `listen`'s promise, for the caller's own
 *  `.catch` and error text. */
export function onBatchStart(listen, onStart, onIdle = () => {}) {
  let batchRunning = false;
  return listen('capture_status', (event) => {
    const running = !!event.payload?.running;
    if (running && !batchRunning) onStart();
    if (!running) onIdle();
    batchRunning = running;
  });
}
