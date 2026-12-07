// batch_serial.js
// Names the running capture batch: a number that changes with every batch,
// the OBS capture test's clip included. The close prompt uses it to tell
// "the batch whose cancel failed" from a later one (#1835).

let serial = 0;

/** Which batch is running: changes with every new batch. */
export function batchSerial() {
  return serial;
}

/** A new batch has reported its first running status. */
export function bumpBatchSerial() {
  serial += 1;
}
