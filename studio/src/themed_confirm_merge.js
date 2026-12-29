// themed_confirm_merge.js
// One themed question for a list that more callers add to while it is open
// (#2130). Splitting several demos in a row ends several scans, and each one
// that ends has copies to ask about. There is one themed dialog, so a second
// question would take the first one's place, leaving the split waiting on
// that answer to wait for good. So a caller whose question is already open
// (or waiting for its turn) adds its items to it, the dialog is drawn again
// with every item, and the one answer settles every caller.
//
// It waits for its turn and is asked again after another dialog took its
// place, as themed_confirm_turn.js's confirmInTurn does, with the same poll
// and wait. The loop is its own for two reasons: it waits only while a themed
// dialog is open (isThemedConfirmOpen, not isAnyDialogOpen), so it opens over
// a window such as Review & fix, which stays open while its Split all runs;
// and a dialog it draws again itself, to add items, is not another dialog
// taking its place.

import { logFrontendEvent } from './ipc_bridge.js';
import { isEnding } from './running_work.js';
import { isThemedConfirmOpen } from './themed_confirm.js';
import { TURN_POLL_MS, waitMs } from './themed_confirm_turn.js';
import { STRINGS } from './strings.js';

const T = STRINGS.THEMED_CONFIRM_MODAL;

/** What `ask` is given to pass on as themedConfirm's `replacedAnswer`. */
const REPLACED = Symbol('another dialog took its place');

/** answerOf's answer for a question none of whose items is left, or that Studio's
 *  end comes before. */
const DROPPED = Symbol('nothing left to ask about');

const defaultIo = {
  dialogOpen: () => isThemedConfirmOpen(),
  wait: (ms) => waitMs(ms),
};

/**
 * `ask(items, replacedAnswer, redraw)` opens the question for `items` with
 * themedConfirm, passing `replacedAnswer` and `redraw` on as its options of
 * those names, and resolves the answer. `name` is the question in the activity log.
 * `merge(items, more)` is the list with `more` added (appended by default).
 * `keep(items)` the items still worth asking about, called before the
 * question opens or is asked again and before `onAnswer`: the queue may have
 * changed while it waited. With none left the question is dropped, as is one
 * still waiting once Studio is on its way out: a Split Studio waits for would
 * otherwise wait for a question that Studio's own window keeps from opening.
 * `onAnswer(answer, items)` runs once per question, with every item kept.
 * `log` and `io` are for tests.
 *
 * Returns `add(items)`: adds them to the question open or waiting for its
 * turn, or asks a new one once no other themed dialog is open. Resolves the
 * answer, after `onAnswer` has run, or null when the question was dropped.
 */
export function createMergedQuestion({
  ask,
  name,
  merge = (items, more) => [...items, ...more],
  keep = (items) => items,
  onAnswer = () => {},
  log = logFrontendEvent,
  io = defaultIo,
}) {
  // The question being asked or waiting for its turn:
  // `{ items, adds, asked, done }`, `adds` how many callers added to it,
  // `asked` the open dialog's promise, null while it waits.
  let pending = null;

  function open(question, redraw = false) {
    question.asked = ask(question.items, REPLACED, redraw);
    return question.asked;
  }

  // Whether any of the question's items is left to ask about.
  function stillAsked(question) {
    question.items = keep(question.items);
    return question.items.length > 0;
  }

  async function answerOf(question) {
    for (let again = false; ; again = true) {
      while (io.dialogOpen() && !isEnding()) await io.wait(TURN_POLL_MS);
      if (isEnding() || !stillAsked(question)) return DROPPED;
      if (again) log(T.mergedAskedAgainLog(name, question.items.length));
      let asked = open(question);
      let answer = await asked;
      // Drawn again with more items by `add`: the newer dialog is this question.
      while (answer === REPLACED && question.asked !== asked) {
        asked = question.asked;
        answer = await asked;
      }
      if (answer !== REPLACED) {
        // Closed: an add from here on asks a question of its own.
        if (pending === question) pending = null;
        return answer;
      }
      question.asked = null;
    }
  }

  async function settle(question) {
    let answer;
    try {
      answer = await answerOf(question);
    } finally {
      // Closed, dropped or failed: an add from here on asks a question of its own.
      if (pending === question) pending = null;
    }
    if (answer === DROPPED) {
      log(T.mergedDroppedLog(name));
      return null;
    }
    await onAnswer(answer, keep(question.items));
    return answer;
  }

  return function add(items) {
    if (pending) {
      pending.items = merge(pending.items, items);
      pending.adds += 1;
      log(T.mergedLog(name, pending.items.length, pending.adds));
      if (pending.asked) open(pending, true);
      return pending.done;
    }
    const question = { items, adds: 1, asked: null, done: null };
    pending = question;
    question.done = settle(question);
    return question.done;
  };
}
