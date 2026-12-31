// demo_in_use.js
// Whether something still names a demo's highlights by its file's path: a
// review, or a batch from before Studio closed whose takes are still to be
// marked. Pointed at another file meanwhile, its row would miss their answers
// and clips, so project_demos.js leaves such a row where it is.

import { isCatchUpMarking } from './batch_catch_up.js';

/**
 * @param {object} app  isReviewOf(path) review_mode.js's. `isMarking()` is for
 *   tests; which demos such a batch has isn't known until it is marked, so
 *   then every demo counts.
 * @returns {Function} `isInUse(demo, { forReview })`. `forReview`: a review
 *   asks about the demo's missing file and is built from the file it gets, so
 *   no review counts.
 */
export function createDemoInUse({ isReviewOf, isMarking = isCatchUpMarking }) {
  return (demo, { forReview = false } = {}) => isMarking() || (!forReview && isReviewOf(demo.path));
}
