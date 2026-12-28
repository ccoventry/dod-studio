// copy_switch.js
// Switches a demo of the project to the better copy the project also has (#1584): the
// Demos page says there is one (better_copy.js, better_copy_notice.js), and here the
// worse one's work moves to it and its row goes, as for a covered demo
// (queue_covered_demos.js, which makes this with its own steps), with Undo.

import { betterCopyOf } from './better_copy.js';
import { broughtAlong, rememberWork, undoWork } from './switch_undo.js';
import { highlightsSetAside } from './set_aside.js';
import { allFound, setAsideFoundIn } from './rescan_carry.js';
import { namesFor } from './copy_names.js';
import { demoJobOf } from './queue_demo_jobs.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

const S = STRINGS.COVERED_DEMOS;

/** How long the messages naming the demos stay up. */
const NAMES_TOAST_MS = 12000;

/**
 * @param {object} steps  createQueueCoveredDemos' own app parts of these names, and of
 *   its steps lookOnDisk(demos), takeOut(plans), giveBackSetAside(gift, added, claimed,
 *   { say }), workTotals(plans), and isKept(demo) whether the user chose to keep it.
 */
export function createCopySwitch({
  getDemos, replaceDemos, getTakeIndex, isHeld, replaceInGroup, openDemo, checkedRows, onMoved, regroupMatches, toast, log,
  isKept, lookOnDisk, takeOut, giveBackSetAside, workTotals,
}) {
  // betterOf's answers for the queue `of`: asked for each row of a draw, and a demo's
  // highlights only change between turns.
  let answers = null;

  /** The better copy of `demo` in the project (betterCopyOf's answer), or null, also
   *  for one the user chose to keep. */
  function betterOf(demo) {
    if (isKept(demo)) return null;
    const demos = getDemos();
    if (answers?.of !== demos) {
      const mine = { of: demos, found: new Map() };
      answers = mine;
      queueMicrotask(() => { if (answers === mine) answers = null; });
    }
    if (!answers.found.has(demo)) answers.found.set(demo, betterCopyOf(demo, demos));
    return answers.found.get(demo);
  }

  /** Why nothing can take `demo` out or put it back now, in words, or null. */
  function heldBack(demo) {
    if (isHeld()) return S.SWITCH_HELD;
    return demoJobOf(demo) ? S.SWITCH_IN_JOB : null;
  }

  /** Puts `demo` back after a switch to `better`, with the work as it was. */
  function undoSwitch({ demo, better, at, ticked, before, after, inGroup }) {
    const demos = getDemos();
    const isThere = demos.includes(better) && !demos.some((d) => d.path === demo.path);
    const why = isThere ? heldBack(better) : S.SWITCH_UNDO_GONE;
    if (why) {
      toast(why, 'info', NAMES_TOAST_MS);
      return;
    }
    const checked = new Set(checkedRows.get());
    undoWork(before, after, getTakeIndex());
    if (inGroup) replaceInGroup(better, demo);
    onMoved(better.streaks);
    replaceDemos(demos.toSpliced(at, 0, demo));
    if (ticked.demo) checked.add(demo.path);
    if (!ticked.better) checked.delete(better.path);
    checkedRows.set([...checked]);
    openDemo(demo);
    log(S.switchUndoneLog(demo.path, fileNameOf(better.path)));
    regroupMatches();
  }

  /** The plan to switch `demo` to `better`, or why not, in words: `{ plan }` or `{ why }`.
   *  Asked again once the disk was looked at, as the queue can have changed meanwhile. */
  function planFor(demo, better) {
    const why = heldBack(demo) ?? heldBack(better);
    if (why) return { why };
    const found = getDemos().includes(demo) ? betterCopyOf(demo, getDemos()) : null;
    if (found?.better !== better) return { why: S.SWITCH_NOTHING };
    if (!allFound(demo, [{ found: setAsideFoundIn(demo, better) }])) {
      const { name, keepers } = namesFor({ demo, keepers: [better] });
      return { why: S.switchLacksWork(name, keepers[0]) };
    }
    return { plan: { demo, keepers: [better], moves: found.moves } };
  }

  /** Whether `better`'s file is still the one that was scanned; if not, why, in words. */
  async function fileTrouble(demo, better) {
    const look = await lookOnDisk([better]);
    if (!look) return S.SWITCH_UNREAD;
    return look.usable.includes(better) && !look.gone.has(better) ? null : S.switchGone(namesFor({ demo, keepers: [better] }).keepers[0]);
  }

  /** Moves the work and takes the row out, all in one turn, and says so. */
  function makeSwitch(plan) {
    const { demo, keepers: [better], moves } = plan;
    const at = getDemos().indexOf(demo);
    const checked = checkedRows.get();
    const ticked = { demo: checked.includes(demo.path), better: checked.includes(better.path) };
    const before = rememberWork([better, demo], getTakeIndex());
    const claimed = new Set();
    const [done] = takeOut([plan], null, claimed);
    if (highlightsSetAside(demo).length > 0) giveBackSetAside({ row: demo, copy: better }, new Set(), claimed, { say: () => {} });
    const after = rememberWork([better, demo], getTakeIndex());
    log(S.switchedLog(demo.path, better.path));
    done.workLines.forEach((line) => log(line));
    const more = better.streaks.length - new Set(moves.map((m) => m.to)).size;
    toast(S.switchedToast(namesFor(plan).keepers[0], { ...workTotals([done]), ...broughtAlong(before, better), more }), 'success', NAMES_TOAST_MS, {
      action: { label: STRINGS.HIGHLIGHTS.UNDO, onClick: () => undoSwitch({ demo, better, at, ticked, before, after, inGroup: done.inGroup }) },
    });
    openDemo(better);
    regroupMatches();
  }

  /** Puts the better copy in `demo`'s place. Resolves whether it did. */
  async function switchCopy(demo) {
    const better = betterOf(demo)?.better;
    let { plan, why } = planFor(demo, better);
    if (plan) why = await fileTrouble(demo, better);
    // From here in one turn.
    if (plan && !why) ({ plan, why } = planFor(demo, better));
    if (why) {
      log(S.switchRefusedLog(demo.path, why));
      toast(why, 'info', NAMES_TOAST_MS);
      return false;
    }
    makeSwitch(plan);
    return true;
  }

  return { betterOf, switchCopy };
}
