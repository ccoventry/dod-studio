// themed_confirm_merge.js
// One themed question for a list that more callers add to while it is open
// (#2130). Splitting several demos in a row ends several scans, and each
// asked its own "use the identical copy?" question: there is one themed
// dialog, so each question took the place of the one before it, which was
// never answered, and the split waiting on that answer never finished. Here
// a caller whose question is already open (or waiting for its turn) adds its
// items to it, the dialog is drawn again with every item, and the one answer
// settles every caller. A question that another dialog takes the place of is
// asked again once that one closes, as themed_confirm_turn.js does.
//
// It opens over a window such as Review & fix, which stays open while its
// Split all runs; only another themed dialog makes it wait.

import { isThemedConfirmOpen } from './themed_confirm.js';

/** How often a waiting question looks whether the themed dialog is free. */
const TURN_POLL_MS = 300;

/** What `ask` is given to pass on as themedConfirm's `replacedAnswer`. */
const REPLACED = Symbol('another dialog took its place');

const defaultIo = {
  dialogOpen: () => isThemedConfirmOpen(),
  wait: (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }),
};

/**
 * `ask(items, replacedAnswer)` opens the question for `items` with
 * themedConfirm, passing `replacedAnswer` on as its `replacedAnswer`, and
 * resolves the answer. `merge(items, more)` is the list with `more` added
 * (appended by default). `onAnswer(answer, items)` runs once per question,
 * with every item it was asked for. `io` is for tests.
 *
 * Returns `add(items)`: adds them to the question open or waiting for its
 * turn, or asks a new one once no other themed dialog is open. Resolves the
 * answer, after `onAnswer` has run.
 */
export function createMergedQuestion({ ask, merge = (items, more) => [...items, ...more], onAnswer = () => {}, io = defaultIo }) {
  // The question being asked or waiting for its turn: `{ items, asked, done }`,
  // `asked` the open dialog's promise, null while it waits.
  let pending = null;

  function open(question) {
    question.asked = ask(question.items, REPLACED);
    return question.asked;
  }

  async function answerOf(question) {
    for (;;) {
      while (io.dialogOpen()) await io.wait(TURN_POLL_MS);
      let asked = open(question);
      let answer = await asked;
      // Drawn again with more items by `add`: the newer dialog is this question.
      while (answer === REPLACED && question.asked !== asked) {
        asked = question.asked;
        answer = await asked;
      }
      if (answer !== REPLACED) {
        // Closed: an add from here on asks a question of its own.
        pending = null;
        return answer;
      }
      question.asked = null;
    }
  }

  async function settle(question) {
    const answer = await answerOf(question);
    await onAnswer(answer, question.items);
    return answer;
  }

  return function add(items) {
    if (pending) {
      pending.items = merge(pending.items, items);
      if (pending.asked) open(pending);
      return pending.done;
    }
    const question = { items, asked: null, done: null };
    pending = question;
    question.done = settle(question);
    return question.done;
  };
}
