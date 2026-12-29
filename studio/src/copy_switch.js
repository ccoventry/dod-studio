// copy_switch.js
// Switches a demo of the project to the better copy the project also has (#1584): the
// Demos page says there is one (better_copy.js, better_copy_notice.js), and here the
// worse one's work moves to it and its row goes, as for a covered demo
// (queue_covered_demos.js, which makes this with its own steps), with Undo.

import { betterCopyOf } from './better_copy.js';
import { copyHolders } from './covered_demos.js';
import { broughtAlong, rememberWork, undoWork } from './switch_undo.js';
import { highlightsSetAside } from './set_aside.js';
import { allFound, setAsideFoundIn } from './rescan_carry.js';
import { NAMES_TOAST_MS, namesFor } from './copy_names.js';
import { demoJobOf } from './queue_demo_jobs.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

const S = STRINGS.COVERED_DEMOS;

/** Which rows were ticked before a switch: the one that left, whose tick passes to the
 *  good copy, or both. */
const ONLY_IT = 'only it';
const BOTH = 'both';

/** What betterCopyOf's answers go by: they are worked out again when one of these changes. */
const shapeOf = (demos) => demos.flatMap((d) => [d, d.streaks, d.missing, d.damage, d.playback_frames, d.path, d.file_tail, d.file_full]);
const sameShape = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);

/**
 * @param {object} steps  createQueueCoveredDemos' own app parts of these names, and of
 *   its steps lookOnDisk(demos), takeOut(plans), giveBackSetAside(gift, added, claimed,
 *   { say }), workTotals(plans), and isKept(demo) whether the user chose to keep it.
 */
export function createCopySwitch({
  getDemos, replaceDemos, getTakeIndex, isHeld, replaceInGroup, openDemo, checkedRows, onMoved, regroupMatches, toast, log,
  isKept, lookOnDisk, takeOut, giveBackSetAside, workTotals,
}) {
  // betterOf's answers and what they went by. Every card of a draw asks, and each mark
  // draws the list again.
  let known = { shape: [], holders: null, answers: new Map() };
  // Checked once a turn, as the queue changes between turns, or with its list of demos.
  let checked = null;

  function answersNow() {
    const demos = getDemos();
    if (checked === demos) return known;
    checked = demos;
    queueMicrotask(() => { checked = null; });
    const shape = shapeOf(demos);
    if (!sameShape(shape, known.shape)) known = { shape, holders: null, answers: new Map() };
    return known;
  }

  /** The better copy of `demo` in the project (betterCopyOf's answer), or null, also
   *  for one the user chose to keep. */
  function betterOf(demo) {
    if (isKept(demo)) return null;
    const now = answersNow();
    if (!now.answers.has(demo)) {
      now.holders ??= copyHolders(getDemos());
      now.answers.set(demo, betterCopyOf(demo, getDemos(), now.holders));
    }
    return now.answers.get(demo);
  }

  /** Why nothing can take `demo` out or put it back now, in words, or null. */
  function heldBack(demo) {
    if (isHeld()) return S.SWITCH_HELD;
    return demoJobOf(demo) ? S.SWITCH_IN_JOB : null;
  }

  /** Puts `demo` back after a switch to `better`, with the work as it was. */
  function undoSwitch(done) {
    const { demo, better, at, ticked, before, after, inGroup } = done;
    const demos = getDemos();
    if (!demos.includes(better) || demos.some((d) => d.path === demo.path)) {
      toast(S.SWITCH_UNDO_GONE, 'info', NAMES_TOAST_MS);
      return;
    }
    if (heldBack(better)) {
      // Pressed, a message goes with its button: this one has it again.
      sayWithUndo(S.SWITCH_UNDO_HELD, 'info', done);
      return;
    }
    const rows = new Set(checkedRows.get());
    undoWork(before, after, getTakeIndex());
    if (inGroup) replaceInGroup(better, demo);
    onMoved(better.streaks);
    replaceDemos(demos.toSpliced(at, 0, demo));
    if (ticked) rows.add(demo.path);
    if (ticked === ONLY_IT) rows.delete(better.path);
    checkedRows.set([...rows]);
    openDemo(demo);
    log(S.switchUndoneLog(demo.path, fileNameOf(better.path)));
    regroupMatches();
  }

  function sayWithUndo(text, type, done) {
    toast(text, type, NAMES_TOAST_MS, { action: { label: STRINGS.HIGHLIGHTS.UNDO, onClick: () => undoSwitch(done) } });
  }

  /** The plan to switch `demo` to `better`, or why not, in words: `{ plan }` or `{ why }`.
   *  Asked again once the disk was looked at, as the queue can have changed meanwhile. */
  function planFor(demo, better) {
    const found = getDemos().includes(demo) ? betterOf(demo) : null;
    if (!better || found?.better !== better) return { why: S.SWITCH_NOTHING };
    const why = heldBack(demo) ?? heldBack(better);
    if (why) return { why };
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
    const rows = checkedRows.get();
    const both = rows.includes(better.path) ? BOTH : ONLY_IT;
    const ticked = rows.includes(demo.path) ? both : null;
    const before = rememberWork([better, demo], getTakeIndex());
    const claimed = new Set();
    const [done] = takeOut([plan], null, claimed);
    if (highlightsSetAside(demo).length > 0) giveBackSetAside({ row: demo, copy: better }, new Set(), claimed, { say: () => {} });
    const after = rememberWork([better, demo], getTakeIndex());
    log(S.switchedLog(demo.path, better.path));
    done.workLines.forEach((line) => log(line));
    const more = better.streaks.length - new Set(moves.map((m) => m.to)).size;
    sayWithUndo(S.switchedToast(namesFor(plan).keepers[0], { ...workTotals([done]), ...broughtAlong(before, better), more }), 'success',
      { demo, better, at, ticked, before, after, inGroup: done.inGroup });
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
