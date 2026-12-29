// catch_up_forget.js
//
// Giving up the clips of a batch that wait for a drive. A batch that ran while
// Studio was closed, with clips on a drive that isn't there, is said so at
// every start (batch_catch_up.js) for as long as the drive is away. That
// message's button ends it for a drive that never comes back: the backend
// (`catch_up_forget.rs`) closes that batch's manifest, and nothing else is
// touched. It can't be taken back, and a drive that does come back is then no
// longer looked at for those clips, so it asks first.

import { forgetWaitingClips } from './ipc_bridge.js';
import { confirmInTurn } from './themed_confirm_turn.js';
import { STRINGS } from './strings.js';

/** How long the message that it is done stays up. */
const FORGOTTEN_TOAST_MS = 6000;

/**
 * @param {object} deps  `toast` shows a message (toast.js); `confirm` and
 *   `forget` are swapped out in tests.
 */
export function createForgetClips({
  toast,
  // In turn: the button is on screen while other questions of the start are open.
  confirm = confirmInTurn,
  forget = (sessionId) => forgetWaitingClips(sessionId),
}) {
  const S = STRINGS.BATCH_CATCH_UP;

  async function ask(batch) {
    const { session_id: sessionId, unchecked, missing_folders: folders } = batch;
    const yes = await confirm(S.forgetMessage(unchecked, folders), { title: S.forgetTitle(unchecked), confirmLabel: S.forgetButton(unchecked) });
    if (!yes) return;
    try {
      const forgotten = await forget(sessionId);
      toast(forgotten > 0 ? S.forgotten(forgotten) : S.FORGET_NONE_LEFT, 'info', FORGOTTEN_TOAST_MS);
    } catch (err) {
      // They still wait: the button again, as the message it was on has gone.
      toast(S.notForgotten(err?.message || err), 'error', 0, { sticky: true, action: actionFor(batch) });
    }
  }

  /** The button for the message about `batch`'s clips that wait for a drive. */
  function actionFor(batch) {
    return { label: S.forgetButton(batch.unchecked), onClick: () => ask(batch) };
  }

  return { actionFor };
}
