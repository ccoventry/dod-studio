// batch_serial.js
// Names the running capture batch: a number that changes with every batch,
// the OBS capture test's clip included. The close prompt uses it to tell
// "the batch whose cancel failed" from a later one (#1835), and to wait,
// after "Cancel batch and close", until that batch's take check has marked
// its clips Captured: the check's result comes in its own event after the
// one that says the batch stopped (#1981).

let serial = 0;
/** The newest batch that has ended with its take check, if one follows,
 *  applied. */
let settledSerial = 0;

/** Ms between looks at whether a batch has settled. */
const SETTLE_POLL_MS = 100;

/** Which batch is running: changes with every new batch. */
export function batchSerial() {
  return serial;
}

/** A new batch has reported its first running status. */
export function bumpBatchSerial() {
  serial += 1;
}

/** The running batch has reported its end. `checkFollows`: its take check's
 *  result (capture_takes_verified) is still to come and marks its clips. */
export function batchStopped(checkFollows) {
  if (!checkFollows) settledSerial = serial;
}

/** The running batch's take check has been applied: its clips are marked. */
export function batchChecked() {
  settledSerial = serial;
}

/** Resolves once batch `id` (a `batchSerial()`) has ended and its take
 *  check, if one follows, has been applied, or after `ms`. */
export async function whenBatchSettled(id, ms) {
  const began = Date.now();
  while (settledSerial < id && Date.now() - began < ms) {
    await new Promise((resolve) => setTimeout(resolve, SETTLE_POLL_MS));
  }
}
