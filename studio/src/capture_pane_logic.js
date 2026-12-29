import { allHighlights } from './set_aside.js';
import { STRINGS } from './strings.js';
import { streakUid } from './take_index.js';

/** How many not-yet-created folders the launch banner names before "...and N more". */
export const MAX_PROBLEM_PATHS_SHOWN = 3;

/** Lists kept: a cancelled batch's takes are checked while its game closes, and each press
 *  of Start meanwhile adds a list too, whether or not its batch then starts. */
const DISPATCHES_KEPT = 20;

/**
 * The batches this window sent, so a report about one is read against its own list of
 * highlights: its indexes mean other highlights in another batch's.
 *
 * A Split, a Repair or a rescan gives a demo new rows with new highlights, also while a
 * batch captures the old ones: `follow(renames)` notes the ids (take_index.js's streakUid)
 * those highlights live on under, and `pointAtQueue` finds them when a take is marked.
 */
export function createDispatches() {
  let sent = [];
  return {
    /** `dispatch`: `{ sessionId, streaks, demoPaths }`, each highlight beside its demo's path. */
    add(dispatch) {
      if (dispatch.streaks) dispatch.queueUids = dispatch.streaks.map((streak, i) => streakUid(dispatch.demoPaths[i], streak));
      sent = [dispatch, ...sent].slice(0, DISPATCHES_KEPT);
    },
    /** `renames`: old id -> new id, as for the take index (renameUidsInTakeIndex). */
    follow(renames) {
      sent.forEach((dispatch) => { dispatch.queueUids = dispatch.queueUids?.map((uid) => renames.get(uid) ?? uid); });
    },
    /** The batch `sessionId`, or null when this window didn't send it. */
    of: (sessionId) => sent.find((dispatch) => dispatch.sessionId === sessionId) ?? null,
  };
}

/** The batches this window sent (capture_pane.js); what gives a demo new rows says so to
 *  `follow` (queue_split.js, queue_repair.js, queue_scan.js). */
export const dispatches = createDispatches();

/**
 * Before a take of `dispatch` is marked: each highlight no longer in `demos`, the queue as
 * it is now, gives its place to the one there under its id. One that isn't there under any
 * id stays, so its row still counts when a split under way brings its work back.
 */
export function pointAtQueue(dispatch, demos) {
  if (!dispatch?.queueUids) return;
  const listed = new Set();
  const byUid = new Map();
  (demos || []).forEach((demo) => allHighlights(demo).forEach((streak) => {
    listed.add(streak);
    byUid.set(streakUid(demo.path, streak), { streak, path: demo.path });
  }));
  const now = dispatch.streaks.map((streak, i) => (listed.has(streak) ? null : byUid.get(dispatch.queueUids[i])));
  dispatch.streaks = dispatch.streaks.map((streak, i) => now[i]?.streak ?? streak);
  dispatch.demoPaths = dispatch.demoPaths.map((path, i) => now[i]?.path ?? path);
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
