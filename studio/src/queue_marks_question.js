// queue_marks_question.js
// Whose marks to use when a Split's piece or a repaired copy was in the queue
// already and takes the original demo's row (#1735): both rows can have work
// on the same highlight, and only the user knows which is right. Asked once
// for the demo, naming each highlight where one of the two would give way
// (queue_swap.js runs it with both rows still queued, so a save meanwhile
// loses nothing). Nothing is asked when what the two hold fits together:
// notes are joined, and what only one has is kept, whatever the answer.

import { logFrontendEvent } from './ipc_bridge.js';
import { isThemedConfirmOpen, themedConfirm } from './themed_confirm.js';
import { confirmInTurn, waitMs } from './themed_confirm_turn.js';
import { keepQueuedPieceWork, matchSplitHighlights, scannedPieces, workText } from './split_carry.js';
import { differingQueuedWork } from './set_aside_work.js';
import { highlightStartSeconds } from './highlight_time.js';
import { clockRound } from './time_format.js';
import { fileNameOf, samePath } from './path_display.js';
import { STRINGS } from './strings.js';

/** The answers: the queued demo's marks stay, the original's take their
 *  place, or the original keeps its row and nothing is swapped. */
export const MARKS = Object.freeze({ QUEUED: 'queued', ORIGINAL: 'original', CANCEL: 'cancel' });

/** In its turn after another question, but over a window such as Review &
 *  fix, which stays open while its Split all runs. */
const io = { confirm: themedConfirm, dialogOpen: isThemedConfirmOpen, wait: waitMs };

/**
 * The question for one swap: `written` the new demos (`[{ path, index }]`),
 * `getDemos()` the queue. Returns `{ answer, beforeSwap }`: `beforeSwap` is
 * swapInScanned's option, and `answer` what it came to, MARKS.QUEUED until
 * then and when there was nothing to ask. `confirm` and `log` are for tests.
 */
export function createMarksQuestion(written, getDemos, { confirm = confirmInTurn, log = logFrontendEvent } = {}) {
  const question = {
    answer: MARKS.QUEUED,
    async beforeSwap(original, queued) {
      question.answer = await askWhoseMarks(original, queued);
      return question.answer !== MARKS.CANCEL;
    },
  };

  async function askWhoseMarks(original, queued) {
    if (queued.length === 0) return MARKS.QUEUED;
    const result = keepQueuedPieceWork(matchSplitHighlights(original, scannedPieces(written, getDemos())), queued);
    const differing = differingQueuedWork(result);
    if (differing.length === 0) return MARKS.QUEUED;
    const S = STRINGS.COVERED_DEMOS;
    const { piece } = differing[0];
    const names = [fileNameOf(piece.path), fileNameOf(original.path)];
    const answer = await confirm(S.marksQuestion(differing.length, ...names), {
      title: S.MARKS_QUESTION_TITLE,
      choices: [{ id: MARKS.QUEUED, label: S.MARKS_KEEP_NEW }, { id: MARKS.ORIGINAL, label: S.MARKS_USE_OLD }],
      details: differing.map(({ from, to }) => ({
        primary: `${clockRound(highlightStartSeconds(from, original.tickrate))} ${from.target_player || `player ${from.player_index}`}`,
        secondary: [S.marksNew(workText(to)), S.marksOld(workText(from))],
      })),
      footer: S.MARKS_QUESTION_FOOTER,
    }, { stillWanted: () => [piece, original].every((d) => getDemos().some((q) => samePath(q.path, d.path))), io });
    // null: a row it was about left the queue, which the swap looks at next.
    const chosen = answer === null ? MARKS.QUEUED : answer || MARKS.CANCEL;
    log(S.marksAnswerLog(...names, differing.length, answer === null ? null : chosen));
    return chosen;
  }

  return question;
}
