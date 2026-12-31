// takes_shortfall_toast.js
// The summary toast for a batch whose takes aren't all on disk, from
// capture_takes_verified. Each clip without a captured take falls into one
// bucket: cut short by the batch's end (#1081), video that stops early
// (#1105), OBS started late (#1109), failed in the game (#1401), no video
// because HLAE's FFmpeg never started (#2082), another picture size than asked
// for (`wrong_size`), never reached
// because the batch ended first (#1434), or missing. Only a real problem makes
// it an error toast: a user's Cancel that cut one clip and left the rest
// unreached is what they asked for, so it is an info toast. A stop for lack of
// room (`room`, #1685) is neither: nothing went wrong with a clip, but the
// player has clips to redo on another drive, so it is a warning, like the
// stop toast before it.

import { STRINGS } from './strings.js';
import { failedClipCount } from './clip_verdict_toasts.js';

/**
 * How many of `total` clips fall into each bucket when `captured` have their
 * take, and what ended the batch.
 */
export function takeShortfall(payload, captured, total) {
  const blocks = payload?.blocks || [];
  // A take whose video stopped early (#1105) is cut_short too, but the
  // batch's end isn't why. The end cuts one clip at most: its `cut_by`.
  const cut = blocks.filter((b) => b.cut_short && !b.short_take);
  const counts = {
    cutShort: cut.length,
    cutBy: cut[0]?.cut_by,
    stoppedEarly: blocks.filter((b) => b.short_take).length,
    // OBS started recording after the clip did (#1109).
    startedLate: blocks.filter((b) => b.started_late_ms && !b.cut_short).length,
    // An OBS take salvaged after OBS's stop failed (#2066).
    obsSalvaged: blocks.filter((b) => b.obs_salvaged && !b.captured).length,
    failed: failedClipCount(payload),
    // A direct-to-video take with sound and no video (#2082).
    noVideo: blocks.filter((b) => b.no_video && !b.captured).length,
    wrongSize: blocks.filter((b) => b.wrong_size && !b.captured).length,
    notReached: blocks.filter((b) => b.not_reached).length,
    endedBy: payload?.ended_by,
  };
  counts.missing = total - captured - counts.cutShort - counts.stoppedEarly
    - counts.startedLate - counts.obsSalvaged - counts.failed - counts.noVideo - counts.wrongSize - counts.notReached;
  return counts;
}

/** Whether `by` (a `cut_by` or `ended_by`) is the user's own doing: a Cancel, or a stop
 *  after a clip. */
export const isOwnStop = (by) => ['cancel', 'after_clip'].includes(by ?? 'cancel');

/**
 * The toast for a batch with `captured` of `total` takes on disk: its text
 * (without the "marked Captured" tail) and 'error' or 'info'.
 */
export function takesShortfallToast(payload, captured, total) {
  const s = takeShortfall(payload, captured, total);
  const problem = s.missing > 0 || s.stoppedEarly > 0 || s.startedLate > 0 || s.obsSalvaged > 0 || s.failed > 0
    || s.noVideo > 0 || s.wrongSize > 0
    || (s.cutShort > 0 && !isOwnStop(s.cutBy) && s.cutBy !== 'room')
    || (s.notReached > 0 && !isOwnStop(s.endedBy) && s.endedBy !== 'room');
  const roomStop = s.endedBy === 'room' && (s.cutShort > 0 || s.notReached > 0);
  const type = problem ? 'error' : roomStop ? 'warning' : 'info';
  return { text: STRINGS.CAPTURE.takesFoundMissing(captured, total, s), type };
}
