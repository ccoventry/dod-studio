// obs_test_flag.js
// Whether the batch running now is a test's, not the user's: an OBS capture
// test's clip (#646) or a Test Capture (#2113). Its own module so
// capture_pane.js and the tests' modules can all import it without importing
// each other. While it is set, the capture pane still shows the batch's
// progress but skips everything that belongs to a real batch: clearing Last
// Batch, the end toasts and OS notifications.

let obsTestBatch = false;
let testCaptureBatch = false;

export function setObsTestBatch(value) {
  obsTestBatch = value === true;
}

export function setTestCaptureBatch(value) {
  testCaptureBatch = value === true;
}

/** An OBS capture test's clip or a Test Capture is running. */
export function isTestBatch() {
  return obsTestBatch || testCaptureBatch;
}
