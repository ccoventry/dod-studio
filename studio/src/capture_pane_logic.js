import { STRINGS } from './strings.js';

/** How many not-yet-created folders the launch banner names before "...and N more". */
export const MAX_PROBLEM_PATHS_SHOWN = 3;

/** Batches whose takes may still be checked: the last one and, after a Cancel, the one
 *  before it, whose game is still closing while the next starts. */
const DISPATCHES_KEPT = 2;

/**
 * The batches this window sent, so a report about one is read against its own list of
 * highlights: its indexes mean other highlights in another batch's.
 */
export function createDispatches() {
  let sent = [];
  return {
    add(dispatch) { sent = [dispatch, ...sent].slice(0, DISPATCHES_KEPT); },
    /** The batch `sessionId`, or null when this window didn't send it. */
    of: (sessionId) => sent.find((dispatch) => dispatch.sessionId === sessionId) ?? null,
  };
}

/**
 * The end-of-batch toast's " 1 highlight marked Captured." / " N highlights
 * marked Captured." suffix, or ''.
 * Render While Capturing marks highlights per clip (#861), before the
 * end-of-batch check runs, so the count is the distinct highlights both passes
 * marked (`markBlockCaptured` fills `dispatch.markedUids`), not the end pass's
 * own changes (#1667).
 */
export function batchMarkedText(dispatch) {
  const n = dispatch?.markedUids?.size || 0;
  return n > 0 ? STRINGS.CAPTURE.highlightsMarkedCaptured(n) : '';
}
