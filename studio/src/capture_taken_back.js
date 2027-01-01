// capture_taken_back.js
// What the user changes while Start Capture Batch gets a batch ready. Its checks,
// Repair first and Steam's sign-in can take minutes, with the lists free to use, so
// the batch is held against the queue again after each wait.

import { noteSent } from './batch_highlights.js';
import { dispatches, pointAtQueue } from './capture_pane_logic.js';
import { isPicked } from './capture_pick.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

/** Whether no other project was opened between two of the page's states. */
export function isSameProject(started, now) {
  return started.projectCount === now.projectCount;
}

/**
 * Takes out of `payload` what was unticked, marked Skip or removed since it was made.
 * `started` is the page's state then and `now` the one it has: another project's queue
 * says nothing of the batch. Returns why it can't start when nothing is left, else null.
 */
export function leaveOutTakenBack(payload, started, now) {
  if (now && isSameProject(started, now)) {
    const wanted = dispatches.wantedNow(payload.session_id, now.currentScannedDemos);
    dispatches.keepOnly(payload, wanted);
    const dropped = wanted.filter((isWanted) => !isWanted).length;
    if (dropped > 0) logFrontendEvent(STRINGS.CAPTURE.droppedBeforeStartLog(dropped, payload.streaks.length));
  }
  if (payload.streaks.length > 0) return null;
  return dispatches.of(payload.session_id).byTick ? STRINGS.CAPTURE.NO_HIGHLIGHTS_SELECTED_WARNING : STRINGS.CAPTURE.CLIP_TAKEN_BACK;
}

/** What Start's questions are about to be asked of: `demos`, with a picked highlight each. */
export function noteAsked(demos) {
  const picked = demos.flatMap((demo) => demo.streaks.filter(isPicked).map((streak) => ({ streak, path: demo.path })));
  const streaks = picked.map(({ streak }) => streak);
  noteSent(streaks);
  return { streaks, demoPaths: picked.map(({ path }) => path) };
}

/**
 * The demos of `ticked` a batch may take once its questions were answered: those of `queue`
 * with a highlight `asked` about (noteAsked's), which a Split or Repair moves, also to a
 * row that was there before. One ticked since was never asked about: `since` is the line
 * that says so, or null.
 */
export function askedAbout(ticked, asked, queue) {
  pointAtQueue(asked, queue);
  const moved = new Set(asked.streaks);
  const tickedNow = ticked.filter((demo) => demo.streaks.some((streak) => moved.has(streak)));
  const left = ticked.length - tickedNow.length;
  return { tickedNow, since: left > 0 ? STRINGS.CAPTURE.tickedSinceAsked(left) : null };
}
