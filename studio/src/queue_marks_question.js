// queue_marks_question.js
// Whose marks to use when a Split's piece or a repaired copy was in the queue
// already, as that file or as an identical copy in another folder (#2444),
// and takes the original demo's row (#1735): both rows can have work
// on the same highlight, and only the user knows which is right. Asked once
// for the demo, naming each highlight where one of the two would give way
// (queue_swap.js runs it with both rows still queued, so a save meanwhile
// loses nothing). What it lists can change while it waits its turn or is open,
// as when another swap puts its work on a row both use (#2444), so an answer
// counts only while the list is the one the user saw. Nothing is asked when
// what the two hold fits together: notes are joined, and what only one has is
// kept, whatever the answer.

import { logFrontendEvent } from './ipc_bridge.js';
import { isThemedConfirmOpen, themedConfirm } from './themed_confirm.js';
import { confirmInTurn, waitMs } from './themed_confirm_turn.js';
import { keepQueuedPieceWork, matchSplitHighlights, scannedPieces, workText, writtenAt } from './split_carry.js';
import { differingQueuedWork } from './set_aside_work.js';
import { highlightStartSeconds } from './highlight_time.js';
import { clockRound } from './time_format.js';
import { namesApart } from './path_display.js';
import { STRINGS } from './strings.js';

/** The answers: the queued demo's marks stay, the original's take their
 *  place, or the original keeps its row and nothing is swapped. */
export const MARKS = Object.freeze({ QUEUED: 'queued', ORIGINAL: 'original', CANCEL: 'cancel' });

/** In its turn after another question, but over a window such as Review &
 *  fix, which stays open while its Split all runs. */
const io = { confirm: themedConfirm, dialogOpen: isThemedConfirmOpen, wait: waitMs };

/** What there is to ask about the swap `look()` gave (queue_swap.js), as the
 *  user sees it: `{ stays, leaves, details }`, the names of the demos that stay
 *  and of the one that leaves, and an entry for each highlight that differs,
 *  none when nothing does. */
function differencesOf(written, { original, queued, rows }) {
  const pieces = scannedPieces(writtenAt(written, rows), rows);
  const differing = differingQueuedWork(keepQueuedPieceWork(matchSplitHighlights(original, pieces), queued));
  const paths = [...new Set(differing.map(({ piece }) => piece.path))];
  const [leaves, ...stays] = namesApart([original.path, ...paths]);
  const { marksOf } = STRINGS.COVERED_DEMOS;
  return {
    stays,
    leaves,
    details: differing.map(({ from, to, piece }) => ({
      primary: `${clockRound(highlightStartSeconds(from, original.tickrate))} ${from.target_player || `player ${from.player_index}`}`,
      secondary: [marksOf(stays[paths.indexOf(piece.path)], workText(to)), marksOf(leaves, workText(from))],
    })),
  };
}

const sameList = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/**
 * The question for one swap: `written` the new demos (`[{ path, index }]`).
 * Returns `{ answer, beforeSwap }`: `beforeSwap` is swapInScanned's option,
 * true at once when there is nothing to ask, or nothing the user hasn't
 * answered, and `answer` what it came to, MARKS.QUEUED until then and when
 * nothing was asked. It asks again only after an answer to another list, or
 * when the list changed before the question could open, so never twice about
 * the same one. `confirm` and `log` are for tests.
 */
export function createMarksQuestion(written, { confirm = confirmInTurn, log = logFrontendEvent } = {}) {
  const S = STRINGS.COVERED_DEMOS;
  // The list the answer is for.
  let answered = null;

  const question = {
    answer: MARKS.QUEUED,
    beforeSwap(look) {
      const now = differencesOf(written, look());
      if (now.details.length > 0) return sameList(now, answered) || askWhoseMarks(now, look);
      question.answer = MARKS.QUEUED;
      return true;
    },
  };

  async function askWhoseMarks(shown, look) {
    const { stays, leaves, details } = shown;
    const again = answered !== null;
    if (again) log(S.marksAskedAgainLog(stays, leaves));
    const unchanged = () => {
      const swap = look();
      return swap !== null && sameList(differencesOf(written, swap), shown);
    };
    const answer = await confirm(S.marksQuestion(details.length, stays, leaves, again), {
      title: S.MARKS_QUESTION_TITLE,
      choices: [{ id: MARKS.QUEUED, label: S.marksUse(stays) }, { id: MARKS.ORIGINAL, label: S.marksUse([leaves]) }],
      details,
      footer: S.MARKS_QUESTION_FOOTER,
    }, { stillWanted: unchanged, io });
    if (answer === null) {
      // Dropped before it opened: the list changed, and the swap runs this
      // again, or a row it was about is gone, which the swap looks at next.
      if (look() === null) log(S.marksAnswerLog(stays, leaves, details.length, null));
      return true;
    }
    answered = shown;
    question.answer = answer || MARKS.CANCEL;
    log(S.marksAnswerLog(stays, leaves, details.length, question.answer));
    return question.answer !== MARKS.CANCEL;
  }

  return question;
}
