// batch_in_game.js — why nothing else may be sent to the game now: a capture
// batch is using it. A demo sent to that game takes the batch's own demo away,
// and the rest of its clips are lost.

import { isCaptureBusy } from './capture_pane.js';
import { isBatchStillRunningInGame } from './batch_catch_up.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** Says in a toast why `what` ('preview' or 'review') can't go to the game:
 *  this Studio runs a batch, or the game may still be capturing one from
 *  before Studio closed or another window's. Returns the line, or null when
 *  the game is free. */
export function refuseWhileBatchInGame(what) {
  const S = STRINGS.BATCH_IN_GAME[what];
  let why = null;
  if (isCaptureBusy()) why = S.CAPTURE_RUNNING;
  else if (isBatchStillRunningInGame()) why = S.STILL_RUNNING_IN_GAME;
  if (why) showToast(why, 'warning');
  return why;
}
