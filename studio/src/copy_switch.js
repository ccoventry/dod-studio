// copy_switch.js
// Switches a demo of the project to the better copy the project also has (#1584): the
// Demos page says there is one (better_copy.js, better_copy_notice.js), and here the
// worse one's work moves to it and its row goes, as for a covered demo
// (queue_covered_demos.js, which makes this with its own steps), with Undo.
//
// A better copy that isn't in the project (outside_copies.js) is scanned first. It takes the
// demo's place only if it is still the better one by its own scan, and otherwise isn't
// added. Undo takes it out again, unless it was marked or noted since: the saved marks that
// came with it (review_library.js) don't count, as they come again with it.

import { betterCopyOf } from './better_copy.js';
import { copyHolders } from './covered_demos.js';
import { broughtAlong, rememberWork, undoWork } from './switch_undo.js';
import { highlightsSetAside } from './set_aside.js';
import { allFound, setAsideFoundIn } from './rescan_carry.js';
import { NAMES_TOAST_MS, namesFor } from './copy_names.js';
import { demoJobOf } from './queue_demo_jobs.js';
import { fileNameOf } from './path_display.js';
import { hasWork } from './split_carry.js';
import { STRINGS } from './strings.js';

const S = STRINGS.COVERED_DEMOS;

/** Which rows were ticked before a switch: the one that left, whose tick passes to the
 *  good copy, or both. */
const ONLY_IT = 'only it';
const BOTH = 'both';

/** A highlight's work that is never saved with its Review mark. */
const NOT_SAVED = ['status', 'statusByHand', 'selected', 'clipName'];

/** What betterCopyOf's answers go by: they are worked out again when one of these changes. */
const shapeOf = (demos) => demos.flatMap((d) => [d, d.streaks, d.missing, d.damage, d.playback_frames, d.path, d.file_tail, d.file_full]);
const sameShape = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);

/**
 * @param {object} steps  createQueueCoveredDemos' own app parts of these names, and of
 *   its steps lookOnDisk(demos), takeOut(plans), giveBackSetAside(gift, added, claimed,
 *   { say }), workTotals(plans), and isKept(demo) whether the user chose to keep it.
 *   Also outside, outside_copies.js's, scan(paths, options) queue_scan.js's, and
 *   isBroughtIn(streak) and lookedUp() review_library.js's: whether a highlight's mark,
 *   note and Kill Range are the saved ones, and the wait for a new demo's.
 */
export function createCopySwitch({
  getDemos, replaceDemos, getTakeIndex, isHeld, replaceInGroup, openDemo, checkedRows, onMoved, regroupMatches, toast, log,
  isKept, lookOnDisk, takeOut, giveBackSetAside, workTotals, outside, scan, isBroughtIn, lookedUp,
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
  function betterHere(demo) {
    if (isKept(demo)) return null;
    const now = answersNow();
    if (!now.answers.has(demo)) {
      now.holders ??= copyHolders(getDemos());
      now.answers.set(demo, betterCopyOf(demo, getDemos(), now.holders));
    }
    return now.answers.get(demo);
  }

  /** The better copy of `demo` in the project, or else on this PC (betterOutside's). */
  const betterOf = (demo) => betterHere(demo) ?? (isKept(demo) ? null : outside.betterOf(demo));

  /** Why nothing can take `demo` out or put it back now, in words, or null. */
  function heldBack(demo) {
    if (isHeld()) return S.SWITCH_HELD;
    return demoJobOf(demo) ? S.SWITCH_IN_JOB : null;
  }

  /** Puts `demo` back after a switch to `better`, with the work as it was. */
  function undoSwitch(done) {
    const { demo, better, at, ticked, before, after, inGroup, brought } = done;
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
    const cameIn = (streak) => isBroughtIn(streak) && NOT_SAVED.every((key) => streak[key] === before.highlights.get(streak)?.[key]);
    const goes = brought && !better.streaks.some((streak) => hasWork(streak) && !cameIn(streak));
    const both = demos.toSpliced(at, 0, demo);
    // First with both: each has its saved marks saved as they were, also when the two
    // have one key and so share them.
    replaceDemos(both);
    if (goes) replaceDemos(both.filter((d) => d !== better));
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
   *  Asked again once the disk was looked at, as the queue can have changed meanwhile.
   *  `known`: betterCopyOf's, for a demo with no highlights to tell a copy by. */
  function planFor(demo, better, { known: copy = null } = {}) {
    const found = getDemos().includes(demo) ? betterHere(demo) ?? (copy && betterCopyOf(demo, [demo, copy], new Map(), copy)) : null;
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

  /** Moves the work and takes the row out, all in one turn, and says so. `brought`: a scan
   *  just added the better one for this, and opens it and groups the matches itself. */
  function makeSwitch(plan, { brought = false } = {}) {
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
      { demo, better, at, ticked, before, after, inGroup: done.inGroup, brought });
    if (brought) return;
    openDemo(better);
    regroupMatches();
  }

  function refuse(demo, why) {
    log(S.switchRefusedLog(demo.path, why));
    toast(why, 'info', NAMES_TOAST_MS);
    return false;
  }

  /** Puts `better`, just scanned, in `demo`'s place, or takes it out again: settleCopies'
   *  part in the scan (queue_scan.js). */
  function settleBrought(demo, better, { takeBackMarks, cancelled }) {
    const name = fileNameOf(better.path);
    if (!getDemos().includes(better)) {
      refuse(demo, S.SWITCH_NOTHING);
      return { leftOut: [], replaced: [] };
    }
    // The scan put it in the list as it was, which may have been looked at this turn.
    checked = null;
    const isHere = getDemos().includes(demo);
    const { plan, why } = isHere && !cancelled ? planFor(demo, better, { known: better }) : { why: cancelled ? S.SWITCH_CANCELLED : S.switchDemoGone(name) };
    if (plan) {
      makeSwitch(plan, { brought: true });
      return { leftOut: [], replaced: [plan] };
    }
    replaceDemos(getDemos().filter((d) => d !== better));
    takeBackMarks(1);
    if (why === S.SWITCH_NOTHING) outside.refuse(demo, better.path);
    refuse(demo, why === S.SWITCH_NOTHING ? S.switchNotBetter(name, !!better.damage) : why);
    return { leftOut: [{ demo: better, keepers: [demo], moves: [] }], replaced: [] };
  }

  /** Scans the better copy at `path`, which isn't in the project, and switches to it. */
  async function bringIn(demo, path) {
    const why = heldBack(demo);
    if (why) return refuse(demo, why);
    let settled = null;
    let later = null;
    let isCancelled = false;
    let row = null;
    await scan([path], {
      besides: demo,
      // With no demo when the file couldn't be read, or the scan was cancelled before it was.
      settle: async ([better], options) => {
        isCancelled = options.cancelled;
        row = options.copies?.[0]?.sameAs ?? null;
        // The good one's saved marks first, so its notes and the demo's are joined.
        const asking = better && await lookedUp();
        // While the user is asked about them the scan ends: it would hold up the next one.
        if (asking) later = asking.answered.then(() => settleLate(demo, better, options)).catch((err) => { log(S.failedLog(err)); return false; });
        else if (better) settled = settleBrought(demo, better, options);
        return settled ?? { leftOut: [], replaced: [] };
      },
    });
    if (later) return later;
    if (!settled && row && !isCancelled) return switchToRow(demo, path, row);
    if (!settled) refuse(demo, isCancelled ? S.SWITCH_CANCELLED : S.switchNotScanned(fileNameOf(path)));
    return settled?.replaced.length > 0;
  }

  /** settleBrought once the user was asked about the saved marks, with the page's part, which
   *  the scan does otherwise. Both stay when nothing can be taken out by then, and nothing is
   *  said in a project that has neither. */
  function settleLate(demo, better, options) {
    if (![demo, better].some((d) => getDemos().includes(d))) {
      log(S.switchRefusedLog(demo.path, S.SWITCH_NOTHING));
      return false;
    }
    const held = heldBack(demo) ?? heldBack(better);
    if (held) return refuse(demo, held);
    const isSwitched = settleBrought(demo, better, options).replaced.length > 0;
    const open = isSwitched ? better : demo;
    if (getDemos().includes(open)) openDemo(open);
    regroupMatches();
    return isSwitched;
  }

  /** Switches `demo` to `row`, which the scan found to be the same demo as the file at `path`.
   *  Its own file is missing, or it would have been the one to switch to: unless the user
   *  has just pointed it at that one, there is nothing to switch to. */
  function switchToRow(demo, path, row) {
    if (betterHere(demo)?.better === row) return switchHere(demo, row);
    outside.refuse(demo, path);
    return refuse(demo, S.switchHasItAlready(fileNameOf(path), row.name || fileNameOf(row.path), !!row.missing));
  }

  /** Switches to the better copy in the project. */
  async function switchHere(demo, better) {
    let { plan, why } = planFor(demo, better);
    if (plan) why = await fileTrouble(demo, better);
    // From here in one turn.
    if (plan && !why) ({ plan, why } = planFor(demo, better));
    if (why) return refuse(demo, why);
    makeSwitch(plan);
    return true;
  }

  // Each demo being switched, with the promise of how it goes.
  const running = new Map();

  /** Puts the better copy in `demo`'s place. Resolves whether it did; pressed again
   *  meanwhile, it is the same switch. */
  function switchCopy(demo) {
    if (running.has(demo)) return running.get(demo);
    const found = betterOf(demo);
    const run = (found?.outside ? bringIn(demo, found.better.path) : switchHere(demo, found?.better)).finally(() => {
      running.delete(demo);
      outside.tell();
    });
    running.set(demo, run);
    return run;
  }

  return { betterOf, switchCopy, isSwitching: (demo) => running.has(demo) };
}
