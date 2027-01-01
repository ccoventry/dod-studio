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
/** A replaced one -> `{ streak, demoPath, moved, arrived }` of the highlight in its
 *  place: which kill there is its kill `k` (null when not all of them went along),
 *  and `arrivals`' note on it. */
const inPlaceOf = new WeakMap();
/** One that took a place -> `{ joined }`, whether it stands for two of the sent ones. */
const arrivals = new WeakMap();
/** One that took a place -> `{ start_index, end_index }`, the kills in it that
 *  the batch was sent for: a repair or a rescan can find more in that life. */
const sentKills = new WeakMap();
/** One that took a place -> `{ start_index, end_index }`, the last match's range in it. */
const matched = new WeakMap();

/** One that work was put on -> its Kill Range then, `rangeOf`'s, or null for one the user set
 *  while its batch runs, before the work came here. */
const given = new WeakMap();

/** `streaks`, in the queue now, go to a batch. */
export function noteSent(streaks) {
  streaks.forEach((streak) => {
    sent.add(streak);
    // One that was replaced and brought back (an Undo) stands for itself again.
    inPlaceOf.delete(streak);
    sentKills.delete(streak);
    arrivals.delete(streak);
    given.delete(streak); // Its range now is the batch's own.
  });
}

/** Whether a batch was sent with `streak`, or with one it stands for. */
export const wasSent = (streak) => sent.has(streak);

/** `streak`'s Kill Range, set or not. */
export function rangeOf({ start_index, end_index, kills = [] }) {
  return { start_index: start_index ?? 0, end_index: end_index ?? Math.max(kills.length - 1, 0) };
}

/** A split, a repair or a rescan put the work of `from` on `to`. */
export function noteRangeGiven(from, to) {
  given.set(to, isRangeSetSince(from) ? null : rangeOf(to));
}

/** Whether `streak` has another Kill Range than it was given then. Every kill is one too,
 *  where it was given fewer. */
export function isRangeSetSince(streak) {
  if (!given.has(streak)) return false;
  const [then, now] = [given.get(streak), rangeOf(streak)];
  return then === null || then.start_index !== now.start_index || then.end_index !== now.end_index;
}

/** Takes a match of the kill matcher (split_carry.js): `to`, of the demo
 *  `piece`, takes `from`'s place in the queue, and `from`'s Kill Range is
 *  `start_index` to `end_index` in it. `at`, where more kills came between
 *  `from`'s, is where each of them sits in `to`. */
export function takesPlace({ from, to, piece, start_index, end_index, narrowed, at }) {
  if (from === to || !sent.has(from)) return;
  // Two in one: two that a repair joined into one life, or `to`, queued
  // already, was sent with a clip of its own. The kills of both are in it.
  const other = sentKills.get(to) ?? (sent.has(to) ? rangeOf(to) : undefined);
  const arrived = arrivals.get(to) ?? { joined: false };
  if (other) arrived.joined = true;
  arrivals.set(to, arrived);
  const shift = start_index - (from.start_index ?? 0);
  sent.add(to);
  inPlaceOf.delete(to); // Nothing stands for it, so no chain comes round to its start.
  const moved = at ? (k) => at[k] : (k) => k + shift;
  inPlaceOf.set(from, { streak: to, demoPath: piece.path, moved: narrowed ? null : moved, arrived });
  // Replaced before: its range was every kill, the batch's may be fewer.
  const own = sentKills.get(from);
  const kills = own ? { start_index: moved(own.start_index) ?? start_index, end_index: moved(own.end_index) ?? end_index } : { start_index, end_index };
  matched.set(to, { start_index, end_index });
  sentKills.set(to, other ? {
    start_index: Math.min(other.start_index, kills.start_index),
    end_index: Math.max(other.end_index, kills.end_index),
  } : kills);
}

/** The kills of `streak` a batch was sent for, `{ start_index, end_index }`,
 *  when it took the place of one it was sent with; else undefined. */
export function killsSentFor(streak) {
  const kills = sentKills.get(streak);
  if (!kills) return undefined;
  // It can hold fewer of them, or none, when two swaps cut the life differently.
  // Bounded here and not at each swap: the next one can bring them back.
  const start_index = Math.max(kills.start_index, 0);
  const end_index = Math.min(kills.end_index, (streak.kills || []).length - 1);
  return start_index <= end_index ? { start_index, end_index } : matched.get(streak);
}

/** `range`, `{ start, end }` in the kills of a replaced highlight, in those of the one in
 *  its `place`; null when that one doesn't hold them all, or holds another clip's too. */
function rangeAt(range, { streak, moved, arrived }) {
  if (!range || !moved || arrived.joined) return null;
  const [start, end] = [moved(range.start), moved(range.end)];
  return start >= 0 && end < (streak.kills || []).length ? { start, end } : null;
}

/** Points `batch`'s `streaks` and `demoPaths` at the highlights that stand for
 *  them now, in the same order, as the batch's report names them by number, and
 *  puts its `killRanges` (capture_pane_logic.js) in those highlights' kills. */
export function followSwaps(batch) {
  const now = batch.streaks.map((streak, i) => {
    let at = { streak, demoPath: batch.demoPaths?.[i] };
    let range = batch.killRanges?.[i] ?? null;
    while (inPlaceOf.has(at.streak)) {
      at = inPlaceOf.get(at.streak);
      range = rangeAt(range, at);
    }
    return { ...at, range: arrivals.get(at.streak)?.joined ? null : range };
  });
  batch.streaks = now.map((n) => n.streak);
  batch.demoPaths = now.map((n) => n.demoPath);
  if (batch.killRanges) batch.killRanges = now.map((n) => n.range);
  return batch;
}
