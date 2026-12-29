// capture_pick.js
// Which highlights Start Capture Batch takes: the ticked ones, or only those the Clips
// page asks for: one alone (Capture again on a row) or a batch's failed ones (Capture the
// 2 again). Every check of a batch asks isPicked(), so such a batch is checked, sized and
// sent as any other, and no tick is touched for it. A tick changed and put back would show
// in the lists meanwhile, and be lost if Studio closed.

// The highlights that are all a batch takes, while it does.
let only = null;
// It is one, captured alone: its tick is left as it is once it is captured, too.
let alone = false;

/** Whether the batch being checked, or the next one, takes `streak`. */
export const isPicked = (streak) => (only ? only.has(streak) : streak.selected === true);

/** Whether the batch being checked takes something else than what is ticked. */
export const isNarrowed = () => only !== null;

/** Whether a batch of one highlight alone is being checked. */
export const isOneAlone = () => alone;

async function narrowedTo(streaks, start) {
  only = new Set(streaks);
  try {
    return await start();
  } finally {
    only = null;
    alone = false;
  }
}

/** Runs `start` (Start Capture Batch's checks) with `streak` as all there is to capture. */
export function withOnly(streak, start) {
  alone = true;
  return narrowedTo([streak], start);
}

/** The same with `streaks`, which count as ticked: a captured one is unticked. */
export const withJust = (streaks, start) => narrowedTo(streaks, start);

/** `to` stands for `from` now: a repaired copy of its demo took its place in the queue
 *  (set_aside_work.js), as Repair first does in the middle of the checks. */
export function carryPick(from, to) {
  if (only?.delete(from)) only.add(to);
}
