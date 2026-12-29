// themed_confirm_turn.js
// A question nobody clicked for, asked in its turn (#1963): it waits until no
// other dialog is open, and when another dialog takes its place before it is
// answered, it is asked again once that one closes. There is one themed
// dialog, and a question it loses is never answered: whatever waits for the
// answer (opening a project, a scan's saved marks) would wait for good.

import { isEnding } from './running_work.js';
import { isAnyDialogOpen, themedConfirm } from './themed_confirm.js';

/** How often a waiting question looks whether the screen is free;
 *  themed_confirm_merge.js waits the same way. */
export const TURN_POLL_MS = 300;

/** Resolves after `ms`: the wait between those looks. */
export function waitMs(ms) {
  return new Promise((resolve) => { setTimeout(resolve, ms); });
}

const REPLACED = Symbol('another dialog took its place');

const defaultIo = {
  confirm: themedConfirm,
  dialogOpen: () => isAnyDialogOpen(),
  wait: waitMs,
};

/**
 * themedConfirm(message, options), in turn. `stillWanted()` is asked each
 * time before it opens: false (what it asks about is gone) drops the question,
 * and so does Studio being on its way out, whose own window it would wait for.
 * Resolves the answer, or null when it was dropped. `io` is for tests.
 */
export async function confirmInTurn(message, options = {}, { stillWanted = () => true, io = defaultIo } = {}) {
  const wanted = () => !isEnding() && stillWanted();
  for (;;) {
    while (wanted() && io.dialogOpen()) await io.wait(TURN_POLL_MS);
    if (!wanted()) return null;
    const answer = await io.confirm(message, { ...options, replacedAnswer: REPLACED });
    if (answer !== REPLACED) return answer;
  }
}
