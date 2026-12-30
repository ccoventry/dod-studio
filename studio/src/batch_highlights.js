// batch_highlights.js
// Which highlight in the queue stands now for one a capture batch was sent
// with. A split, a repair or a rescan whose scan ends while the batch runs
// puts new highlight objects there, while the batch's report names the ones it
// was sent with: marked on those, the clip's Captured status and its take were
// lost, and the next batch captured it again. So set_aside_work.js, which
// moves the work, says here what took a highlight's place, as does
// capture_pane_logic.js's pointAtQueue for a demo taken out and added again, and
// the batch's list is read through that. A copy of a demo never
// takes its row's place while a batch runs (queue_covered_demos.js).

/** The highlights batches were sent with, and those that took their places. */
const sent = new WeakSet();
/** A replaced one -> `{ streak, demoPath }` of the highlight in its place. */
const inPlaceOf = new WeakMap();
/** One that took a place -> `{ start_index, end_index }`, the kills in it that
 *  the batch was sent for: a repair or a rescan can find more in that life. */
const sentKills = new WeakMap();

/** `streaks`, in the queue now, go to a batch. */
export function noteSent(streaks) {
  streaks.forEach((streak) => {
    sent.add(streak);
    // One that was replaced and brought back (an Undo) stands for itself again.
    inPlaceOf.delete(streak);
    sentKills.delete(streak);
  });
}

/** Whether a batch was sent with `streak`, or with one it stands for. */
export const wasSent = (streak) => sent.has(streak);

/** `streak`'s Kill Range, set or not. */
export function rangeOf({ start_index, end_index, kills = [] }) {
  return { start_index: start_index ?? 0, end_index: end_index ?? Math.max(kills.length - 1, 0) };
}

/** Takes a match of the kill matcher (split_carry.js): `to`, of the demo
 *  `piece`, takes `from`'s place in the queue, and `from`'s Kill Range is
 *  `start_index` to `end_index` in it. */
export function takesPlace({ from, to, piece, start_index, end_index }) {
  if (from === to || !sent.has(from)) return;
  // Two in one: two that a repair joined into one life, or `to`, queued
  // already, was sent with a clip of its own. The kills of both are in it.
  const other = sentKills.get(to) ?? (sent.has(to) ? rangeOf(to) : undefined);
  sent.add(to);
  inPlaceOf.delete(to); // Nothing stands for it, so no chain comes round to its start.
  inPlaceOf.set(from, { streak: to, demoPath: piece.path });
  // Replaced before: its range was every kill, the batch's may be fewer.
  const own = sentKills.get(from);
  const shift = start_index - (from.start_index ?? 0);
  const kills = own ? { start_index: own.start_index + shift, end_index: own.end_index + shift } : { start_index, end_index };
  sentKills.set(to, other ? {
    start_index: Math.min(other.start_index, kills.start_index),
    end_index: Math.max(other.end_index, kills.end_index),
  } : kills);
}

/** The kills of `streak` a batch was sent for, `{ start_index, end_index }`,
 *  when it took the place of one it was sent with; else undefined. */
export const killsSentFor = (streak) => sentKills.get(streak);

/** Points `batch`'s `streaks` and `demoPaths` at the highlights that stand for
 *  them now, in the same order, as the batch's report names them by number. */
export function followSwaps(batch) {
  const now = batch.streaks.map((streak, i) => {
    let at = { streak, demoPath: batch.demoPaths?.[i] };
    while (inPlaceOf.has(at.streak)) at = inPlaceOf.get(at.streak);
    return at;
  });
  batch.streaks = now.map((n) => n.streak);
  batch.demoPaths = now.map((n) => n.demoPath);
  return batch;
}
