// batch_cancel.js — a capture batch that Cancel Batch was pressed on, until it
// has ended. The cancel answers at once, while the batch still closes its game
// and checks its takes, so Start Capture stays off until its last report.

/** A cancelled batch reports as it closes and checks its takes. One silent
 *  this long no longer keeps Start off, or a lost last report would for good;
 *  the backend refuses a Start while a batch really runs. */
export const SILENT_MS = 2 * 60 * 1000;

/** `onSilent()` runs when a cancelled batch has been silent for SILENT_MS. */
export function createBatchCancel({ onSilent }) {
  let asked = false;
  let timer = null;

  const over = () => {
    asked = false;
    clearTimeout(timer);
  };
  const wait = () => {
    clearTimeout(timer);
    timer = setTimeout(() => { over(); onSilent(); }, SILENT_MS);
  };

  return {
    /** Whether Cancel Batch was pressed on a batch that has not ended. */
    isAsked: () => asked,
    /** Cancel Batch was pressed. */
    ask() { asked = true; wait(); },
    /** The batch reported that it still runs. */
    heard() { if (asked) wait(); },
    /** The batch ended, never started, or its cancel failed. */
    over,
  };
}
