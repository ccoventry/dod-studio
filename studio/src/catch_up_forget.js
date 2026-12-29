// catch_up_forget.js
//
// Clips that wait for a drive, and giving them up. A batch that ran while
// Studio was closed, with clips on a drive that isn't there, is said so at
// every start (batch_catch_up.js) for as long as the drive is away: one
// message for all such batches, as they mostly wait for the same drive. Its
// button ends that for a drive that never comes back: the backend
// (`catch_up_forget.rs`) closes those batches' manifests, and nothing else is
// touched. It can't be taken back, and a drive that does come back is then no
// longer looked at for those clips, so it asks first.
//
// The message can be up for hours, and so can the question: the drive is
// looked for again at the button and at the yes, and clips that are there by
// then are checked, not forgotten.

import { forgetWaitingClips } from './ipc_bridge.js';
import { confirmInTurn } from './themed_confirm_turn.js';
import { STRINGS } from './strings.js';

/** How long the message that it is done stays up. */
const FORGOTTEN_TOAST_MS = 6000;

const clipsIn = (batches) => batches.reduce((n, batch) => n + batch.unchecked, 0);
const foldersOf = (batches) => [...new Set(batches.flatMap((batch) => batch.missing_folders || []))];

/**
 * @param {object} deps  `toast` shows a message (toast.js);
 *   `lookAgain(batches)` looks for the drives once more (batch_catch_up.js) and
 *   resolves the batches that still wait, or null once it has dealt with them;
 *   `confirm` and `forget` are swapped out in tests.
 */
export function createForgetClips({
  toast,
  lookAgain,
  // In turn: the button is on screen while other questions of the start are open.
  confirm = confirmInTurn,
  forget = (sessionId) => forgetWaitingClips(sessionId),
}) {
  const S = STRINGS.BATCH_CATCH_UP;

  /** The batches of `batches` that still wait, after saying so when none does. */
  async function stillWaiting(batches) {
    const waiting = await lookAgain(batches);
    if (waiting?.length === 0) toast(S.FORGET_NONE_LEFT, 'info', FORGOTTEN_TOAST_MS);
    return waiting || [];
  }

  /** Forgets each of `batches`, one that fails not stopping the others. */
  async function forgetAll(batches) {
    let forgotten = 0;
    const failed = [];
    const reasons = new Set();
    for (const batch of batches) {
      try {
        forgotten += await forget(batch.session_id);
      } catch (err) {
        failed.push(batch);
        reasons.add(String(err?.message || err));
      }
    }
    if (forgotten > 0) toast(S.forgotten(forgotten), 'info', FORGOTTEN_TOAST_MS);
    else if (!failed.length) toast(S.FORGET_NONE_LEFT, 'info', FORGOTTEN_TOAST_MS);
    if (failed.length) sayWithButton(S.notForgotten(clipsIn(failed), [...reasons].join('; ')), 'error', failed);
  }

  async function ask(batches) {
    let asked = batches;
    try {
      asked = await stillWaiting(batches);
      if (!asked.length) return;
      const clips = clipsIn(asked);
      const yes = await confirm(S.forgetMessage(clips, asked.length, foldersOf(asked)), { title: S.forgetTitle(clips), confirmLabel: S.forgetButton(clips), destructive: true });
      if (!yes) return;
      const waiting = await stillWaiting(asked);
      if (waiting.length) await forgetAll(waiting);
    } catch (err) {
      sayWithButton(S.notForgotten(clipsIn(asked), err?.message || err), 'error', asked);
    }
  }

  /** Shows `text` until it is answered or closed, with the button for `batches`. */
  function sayWithButton(text, kind, batches) {
    toast(text, kind, 0, { sticky: true, action: { label: S.forgetButton(clipsIn(batches)), onClick: () => ask(batches) } });
  }

  /** Says that clips of `batches` wait for a drive, if there are any. */
  function tell(batches) {
    if (!batches.length) return;
    const text = S.notChecked(clipsIn(batches), batches.length, foldersOf(batches));
    // Of several, it would be unclear whose.
    const alone = batches.length === 1 && !batches[0].blocks?.length && batches[0].others_checked;
    sayWithButton(text + (alone ? S.OTHERS_CHECKED : ''), 'info', batches);
  }

  return { tell };
}
