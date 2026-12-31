import { STRINGS } from './strings.js';
import { followSwaps, noteSent } from './batch_highlights.js';

/** How many not-yet-created folders the launch banner names before "...and N more". */
export const MAX_PROBLEM_PATHS_SHOWN = 3;

/** Lists kept: a cancelled batch's takes are checked while its game closes, and each press
 *  of Start meanwhile adds a list too, whether or not its batch then starts. */
const DISPATCHES_KEPT = 20;

/**
 * The batches this window sent, so a report about one is read against its own list of
 * highlights: its indexes mean other highlights in another batch's.
 */
export function createDispatches() {
  let sent = [];
  return {
    add(dispatch) {
      noteSent(dispatch.streaks || []);
      sent = [dispatch, ...sent].slice(0, DISPATCHES_KEPT);
    },
    /** The batch `sessionId`, or null when this window didn't send it. Its highlights are
     *  the ones in the queue now: a split or a repair can end while it runs (#1735). */
    of(sessionId) {
      const dispatch = sent.find((d) => d.sessionId === sessionId);
      if (!dispatch) return null;
      return dispatch.streaks ? followSwaps(dispatch) : dispatch;
    },
  };
}

/**
 * Whether the check at a batch's end, or of one clip as it settles (Render
 * While Capturing), left something new in the project to show and save: a
 * highlight's status, or a new take. A clip that was Captured before and is captured again only gets the take, and one of ours always has
 * one (`dispatch` is null for a batch this window didn't send).
 */
export function checkChangedProject({ advanced, markCleared, captured }, dispatch) {
  return advanced > 0 || markCleared || (!!dispatch && captured > 0);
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
