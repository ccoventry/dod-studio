import { allHighlights } from './set_aside.js';
import { STRINGS } from './strings.js';
import { streakUid } from './take_index.js';
import { followSwaps, noteSent, rangeOf, takesPlace } from './batch_highlights.js';

/** How many not-yet-created folders the launch banner names before "...and N more". */
export const MAX_PROBLEM_PATHS_SHOWN = 3;

/** Lists kept: a cancelled batch's takes are checked while its game closes, and each press
 *  of Start meanwhile adds a list too, whether or not its batch then starts. */
const DISPATCHES_KEPT = 20;

/**
 * The batches this window sent, so a report about one is read against its own list of
 * highlights: its indexes mean other highlights in another batch's.
 *
 * A list holds the highlights themselves. A Split, a Repair or a rescan gives a demo new
 * ones, also while a batch captures the old: `of` reads the list through those swaps
 * (batch_highlights.js).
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

/** The batches this window sent (capture_pane.js). */
export const dispatches = createDispatches();

/**
 * Before a take of `dispatch` is marked: brings its list in line with `demos`, the queue as
 * it is now. A demo may have been pointed at another file, or taken out and added again,
 * whose highlight is found by its id. One in no row stays: a split under way brings it back.
 */
export function pointAtQueue(dispatch, demos) {
  if (!dispatch?.streaks) return;
  const pathOf = new Map();
  const byUid = new Map();
  (demos || []).forEach((demo) => allHighlights(demo).forEach((streak) => {
    pathOf.set(streak, demo.path);
    byUid.set(streakUid(demo.path, streak), streak);
  }));
  dispatch.streaks.forEach((from, i) => {
    const to = pathOf.has(from) ? null : byUid.get(streakUid(dispatch.demoPaths[i], from));
    if (!to) return;
    // An id is the first and last kill, so a newer scan can have more in between
    // (rescan_carry.js's findIn): a Kill Range then says nothing of the same kills.
    const same = (to.kills || []).length === (from.kills || []).length;
    takesPlace({ from, to, piece: { path: pathOf.get(to) }, ...rangeOf(same ? from : to) });
  });
  followSwaps(dispatch);
  dispatch.demoPaths = dispatch.demoPaths.map((path, i) => pathOf.get(dispatch.streaks[i]) ?? path);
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
