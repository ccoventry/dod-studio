import { STRINGS } from './strings.js';
import { BYTES_PER_MB } from './byte_size.js';

/** How many not-yet-created folders the launch banner names before "...and N more". */
export const MAX_PROBLEM_PATHS_SHOWN = 3;

export function formatPreviewSize(bytes) {
  return STRINGS.CAPTURE.megabytesLabel((bytes / BYTES_PER_MB).toFixed(2));
}

/**
 * Render While Capturing marks a highlight Captured as each clip settles
 * (#861), so the end-of-batch check finds it already marked and counts none.
 * The dispatch keeps what those per-clip marks advanced, for the final
 * toast's count (#1667).
 */
export function addClipMarked(dispatch, advanced) {
  if (!dispatch || !(advanced > 0)) return;
  dispatch.clipMarked = (dispatch.clipMarked || 0) + advanced;
}

/** Every highlight this batch moved to Captured: the per-clip marks plus the end-of-batch ones. */
export function batchMarkedCount(dispatch, advancedAtEnd) {
  return (dispatch?.clipMarked || 0) + advancedAtEnd;
}
