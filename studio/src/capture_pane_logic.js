import { killRangeOf } from './captured_range.js';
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
    /** `payload` as it leaves for the backend, its batch keeping the Kill Range each
     *  highlight has now: its `streaks` are the rows' own, which can change from here on. */
    sent(payload) {
      const dispatch = this.of(payload.session_id);
      if (dispatch) dispatch.killRanges = dispatch.streaks.map(killRangeOf);
      return payload;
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
