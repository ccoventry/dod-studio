// demo_in_use.js
// Whether a review or a capture batch still names a demo's highlights by its
// file's path. Pointed at another file meanwhile, its row would miss their
// answers and clips, so project_demos.js leaves such a row where it is.

import { isCatchUpMarking } from './batch_catch_up.js';
import { wasSent } from './batch_highlights.js';

/**
 * @param {object} app  isBatchHeld() whether a capture batch runs or starts
 *   (batch_guard.js), isReviewOf(path) review_mode.js's. `isMarking()`, whether
 *   a batch from before Studio closed is still to be marked, whose demos
 *   aren't known until then, is for tests.
 * @returns {Function} `isInUse(demo, { forReview })`. A batch uses the demos it
 *   was sent with; Start's own checks come before that and use none yet.
 *   `forReview`: a review asks about the demo's missing file, and is built
 *   from the file it gets, so no review counts.
 */
export function createDemoInUse({ isBatchHeld, isReviewOf, isMarking = isCatchUpMarking }) {
  return (demo, { forReview = false } = {}) => isMarking()
    || (isBatchHeld() && (demo.streaks || []).some(wasSent))
    || (!forReview && isReviewOf(demo.path));
}
