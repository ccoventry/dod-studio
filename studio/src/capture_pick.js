// capture_pick.js
// Which highlights Start Capture Batch takes: the ticked ones, or one alone while the
// Clips page's Capture again runs. Every check of a batch asks isPicked(), so a batch of
// one is checked, sized and sent as any other, and no tick is touched for it. A tick
// changed and put back would show in the lists meanwhile, and be lost if Studio closed.

// The one highlight, while it is all a batch takes.
let only = null;

/** Whether the batch being checked, or the next one, takes `streak`. */
export const isPicked = (streak) => (only ? streak === only : streak.selected === true);

/** Whether a batch of one highlight is being checked. */
export const isOneAlone = () => only !== null;

/** Runs `start` (Start Capture Batch's checks) with `streak` as all there is to capture. */
export async function withOnly(streak, start) {
  only = streak;
  try {
    return await start();
  } finally {
    only = null;
  }
}

/** `to` stands for `from` now: a repaired copy of its demo took its place in the queue
 *  (set_aside_work.js), as Repair first does in the middle of the checks. */
export function carryPick(from, to) {
  if (only && only === from) only = to;
}
