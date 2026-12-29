// batch_highlights.js
// Which highlight in the queue stands now for one a capture batch was sent
// with. A split, a repair or a rescan whose scan ends while the batch runs
// puts new highlight objects there, while the batch's report names the ones it
// was sent with: marked on those, the clip's Captured status and its take were
// lost, and the next batch captured it again. So set_aside_work.js, which
// moves the work, says here what took a highlight's place, and the batch's
// list is read through that (capture_pane_logic.js). A copy of a demo never
// takes its row's place while a batch runs (queue_covered_demos.js).

/** The highlights batches were sent with, and those that took their places. */
const sent = new WeakSet();
/** A replaced one -> `{ streak, demoPath }` of the highlight in its place. */
const inPlaceOf = new WeakMap();

/** `streaks`, in the queue now, go to a batch. */
export function noteSent(streaks) {
  streaks.forEach((streak) => {
    sent.add(streak);
    // One that was replaced and brought back (an Undo) stands for itself again.
    inPlaceOf.delete(streak);
  });
}

/** Whether a batch was sent with `streak`, or with one it stands for. */
export const wasSent = (streak) => sent.has(streak);

/** `to`, of the demo at `demoPath`, takes `from`'s place in the queue. */
export function takesPlace(from, to, demoPath) {
  if (from === to || !sent.has(from)) return;
  noteSent([to]); // Nothing stands for it, so no chain comes round to its start.
  inPlaceOf.set(from, { streak: to, demoPath });
}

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
