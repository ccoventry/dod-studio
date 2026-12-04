import { STRINGS } from './strings.js';
import { BYTES_PER_MB } from './byte_size.js';

/** How many not-yet-created folders the launch banner names before "...and N more". */
export const MAX_PROBLEM_PATHS_SHOWN = 3;

export function formatPreviewSize(bytes) {
  return STRINGS.CAPTURE.megabytesLabel((bytes / BYTES_PER_MB).toFixed(2));
}

/**
 * The end-of-batch toast's " N highlight(s) marked Captured." suffix, or ''.
 * Render While Capturing marks highlights per clip (#861), before the
 * end-of-batch check runs, so the count is the distinct highlights both passes
 * marked (`markBlockCaptured` fills `dispatch.markedUids`), not the end pass's
 * own changes (#1667).
 */
export function batchMarkedText(dispatch) {
  const n = dispatch?.markedUids?.size || 0;
  return n > 0 ? STRINGS.CAPTURE.highlightsMarkedCaptured(n) : '';
}
