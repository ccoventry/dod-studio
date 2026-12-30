// captured_range.js
// The Kill Range a highlight's newest take was captured with, and the row's word for a
// highlight whose range is another one now. A range changed while its batch runs, or any
// time after, leaves the take with the earlier kills: the clip still counts as Captured,
// and its row says it was changed since.
//
// Kept on the highlight as `capturedRange` (`{ start, end }`, places in `kills`), so it is
// saved with the project. A scan that numbers the kills another way finds the take's own
// again (split_carry.js). A highlight without one was captured before Studio kept it or
// while Studio was closed, or no longer holds its take's kills: its range is not known,
// never a difference.

import { killsSentFor } from './batch_highlights.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { STRINGS } from './strings.js';

const CLIP_STATUSES = [HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.RENDERED];

const sameRange = (a, b) => a?.start === b?.start && a?.end === b?.end;

/** The highlight's Kill Range now, `{ start, end }`, or null for one with no kills kept. */
export function killRangeOf(streak) {
  const last = (streak.kills || []).length - 1;
  if (last < 0) return null;
  const end = Math.min(streak.end_index ?? last, last);
  return { start: Math.min(streak.start_index ?? 0, end), end };
}

/** The range the take has, when the highlight has another one now, else null. A status set
 *  by hand speaks for no take. */
function earlierRange(streak) {
  if (!streak.capturedRange || streak.statusByHand || !CLIP_STATUSES.includes(streak.status)) return null;
  return sameRange(streak.capturedRange, killRangeOf(streak)) ? null : streak.capturedRange;
}

/** The row's word for it, `{ label, title }`, or null for nothing to say. */
export function changedSinceCapture(streak) {
  const had = earlierRange(streak);
  if (!had) return null;
  const H = STRINGS.HIGHLIGHTS;
  return { label: H.CHANGED_SINCE, title: H.changedSinceTitle(had.start + 1, had.end + 1) };
}

/**
 * Records that the highlight's newest take has `range` (killRangeOf's), or that its range
 * isn't known (null). Returns whether the row's word changes with it.
 */
export function noteCapturedRange(streak, range) {
  const before = earlierRange(streak);
  if (range) streak.capturedRange = range;
  else delete streak.capturedRange;
  return !sameRange(before, earlierRange(streak));
}

/** `range`, the Kill Range a batch was sent with, in the kills of `streak`: when it took the
 *  place of the highlight sent (batch_highlights.js), its kills can be numbered another way.
 *  Null when the kills found there are more or fewer: two highlights joined into one, or a
 *  range changed before the swap. */
export function rangeSentFor(streak, range) {
  const now = killsSentFor(streak);
  if (!now || !range) return range;
  const { start_index: start, end_index: end } = now;
  return end - start === range.end - range.start ? { start, end } : null;
}

/** Gives `to` the range `from`'s take has, as its status moves there. `at` is where
 *  `from`'s first kill sits among `to`'s kills; a take with kills `to` lacks has no
 *  range there. */
export function carryCapturedRange(from, to, at) {
  const range = from.capturedRange && { start: at + from.capturedRange.start, end: at + from.capturedRange.end };
  noteCapturedRange(to, range && range.start >= 0 && range.end < (to.kills || []).length ? range : null);
}
