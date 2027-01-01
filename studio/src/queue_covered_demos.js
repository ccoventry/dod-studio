// queue_covered_demos.js
// One copy of each recording in the project (#1963): takes out the demos
// whose highlights are all in another copy that stays (covered_demos.js) and
// moves their work to it (covered_demo_work.js). Twice:
// - after a scan the user started (settleAdded): a demo just added that is
//   covered doesn't get a row, nor does one that is another cut off before its
//   end, and one that covers a demo already in the project takes its place;
// - when a project opens (offerOnOpen): the copies already in it are listed
//   and go only on a yes. A no is kept in the project (`keptCopies`, the
//   demos' file keys), so those aren't asked about again, nor replaced by a scan.
// And once more when the user asks: a damaged demo stays beside its good copy, the
// Demos page says so (better_copy.js), and Switch takes it out the same way
// (copy_switch.js), with Undo.
//
// Only rows leave the queue: no file on disk is touched. A demo already in
// the project stays while something may still send work for its highlights
// by id: a running batch, one being caught up on, or a review in the game.
// So does one just added once its scan is over and the question about its
// saved marks was open: it is a row like any other by then. And so does one
// being split or repaired, whose job takes its row out itself and would scan
// its pieces or repaired copy back in after a remove (#2137). One that still
// holds work whose highlights its scan didn't have (set_aside.js) stays for it.
//
// A scan that adds a copy of it settles that too: the best copy that stays,
// as the whole demo beside a damaged one, gets that work (giftsFor), and the
// row can then leave: its own work moves first, as that came later.
//
// The files are looked at first: a copy that is gone or was replaced on disk
// holds nothing, whatever its row says. The queue can change during that look,
// so what leaves is worked out after it, and done in the same turn.

import { demosNotAsScanned, filesExist, logFrontendEvent } from './ipc_bridge.js';
import { copyHolders, cutOffCopies, cutOffMoves, demosWithCopies, findCoveredDemos, piecesOf } from './covered_demos.js';
import { createCopySwitch } from './copy_switch.js';
import { SAVED_WORK, WORK, differingMarks, movedUids, moveWork, moveWorkOverSaved } from './covered_demo_work.js';
import { hasWork, workLossLines, workText } from './split_carry.js';
import { first } from './copy_order.js';
import { gaveWayCount, highlightsSetAside, keepSetAside } from './set_aside.js';
import { allFound, applyRescanWork, matchSetAside, setAsideFoundIn } from './rescan_carry.js';
import { NAMES_TOAST_MS, namesFor } from './copy_names.js';
import { renameUidsInTakeIndex } from './take_index.js';
import { queueProgress } from './queue_progress.js';
import { highlightStartSeconds } from './highlight_time.js';
import { clockRound } from './time_format.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { confirmInTurn } from './themed_confirm_turn.js';
import { demoJobOf } from './queue_demo_jobs.js';
import { eitherIsDamaged, endsDiffer, knownDemo } from './demo_identity.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.COVERED_DEMOS;

/** Demos a scan left out that get a log line each; the rest share one line of names. */
export const LEFT_OUT_LINES_MAX = 20;

/** How often takeOut marks the project unsaved: replaceDemos does, once. */
const TAKE_OUT_MARKS = 1;

/** The parts of a highlight's work the saved Review marks can hold, and the
 *  tick a saved Skip would keep out. */
const SAVED_PARTS = new Set([WORK.MARK, WORK.NOTE, WORK.RANGE, WORK.TICK]);

/** How many highlights of `plans` had work that moved, work kept out, a
 *  status that replaced the staying copy's, and marks that differ. */
function workTotals(plans) {
  const sum = (key) => plans.reduce((n, p) => n + p[key], 0);
  return { moved: sum('moved'), keptOut: sum('keptOut'), overruled: sum('overruled'), differ: sum('differ') };
}

/** One entry of the question: the copy's name, then a "Remove:" line with
 *  its folder and a "Keep:" line naming where its highlights are, so the two
 *  folders of same-named copies are never run together. */
function offerEntry({ demo, keepers }, gone) {
  const own = fileNameOf(demo.path).toLowerCase();
  const kept = keepers.map((k) => ({
    folder: shortFolder(folderOf(k.path)),
    name: fileNameOf(k.path).toLowerCase() === own ? null : fileNameOf(k.path),
  }));
  return {
    primary: fileNameOf(demo.path),
    secondary: [
      S.offerRemoveLine(shortFolder(folderOf(demo.path)), gone.has(demo)),
      S.offerKeepLine(kept, demo.streaks.length),
    ],
    title: S.offerPathsTitle(demo.path, keepers.map((k) => k.path)),
  };
}

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, replaceDemos(demos) queue_state.js's replace (it
 *   redraws and marks the project unsaved), getTakeIndex();
 *   lookedUp() and isBroughtIn(streak) review_library.js's, so a demo's
 *   saved marks are on it first, and are told from the project's own work;
 *   isHeld() whether a batch or a review may still name highlights by id;
 *   replaceInGroup(gone, replacement) demo_groups.js's replacePart;
 *   openDemo(demo) opens its row;
 *   checkedRows `{ get, set }`, the paths of the ticked rows;
 *   onMoved(streaks) works out the texts of highlights whose Kill Range may
 *   have changed; redrawDemos(demos) draws the rows and what Highlight
 *   Details shows of those demos, whose set-aside work moved or whose
 *   repeats it changes;
 *   regroupMatches() after demos left; markDirty(); and
 *   saveIfOnlyChange(change) project_session.js's, for a no;
 *   outside outside_copies.js's, and scan(paths, options) queue_scan.js's
 *   triggerAutoScan, for a better copy that isn't in the project.
 *   `disk`, `ask`, `toast`, `log`, `now` and `progress` are for tests.
 */
export function createQueueCoveredDemos({
  getDemos,
  replaceDemos,
  getTakeIndex,
  lookedUp = async () => null,
  isBroughtIn = () => false,
  isHeld = () => false,
  replaceInGroup = () => {},
  openDemo = () => {},
  checkedRows = { get: () => [], set: () => {} },
  onMoved = () => {},
  redrawDemos = () => {},
  regroupMatches = () => {},
  markDirty = () => {},
  saveIfOnlyChange = async (change) => change(),
  outside = { betterOf: () => null, opened: () => {}, refuse: () => {}, tell: () => {}, onChange: () => () => {} },
  scan = async () => false,
  disk = { exist: filesExist, notAsScanned: demosNotAsScanned },
  ask = confirmInTurn,
  toast = showToast,
  log = logFrontendEvent,
  now = () => Date.now(),
  progress = queueProgress(),
}) {
  // The file keys of the copies the user chose to keep.
  let kept = new Set();
  // Staying highlights whose only marks came with a demo just added that left
  // for theirs, which had them from the saved ones.
  const savedOnly = new WeakSet();
  // The settling of demos just added, one's late part included (settled).
  let settling = Promise.resolve();
  const noteSettling = (work) => { settling = Promise.allSettled([settling, work]); };
  const noted = (settle) => (...args) => {
    const work = settle(...args);
    noteSettling(work);
    return work;
  };

  /** Which of `demos` are gone from disk, and which can be trusted to be the
   *  files that were scanned. Null when the disk couldn't be asked. */
  async function lookOnDisk(demos) {
    const paths = demos.map((d) => d.path);
    const found = await disk.exist(paths);
    if (!Array.isArray(found)) return null;
    const there = demos.filter((_, i) => found[i]);
    const notAsScanned = await disk.notAsScanned(there.map((d) => knownDemo(d)));
    if (!Array.isArray(notAsScanned)) return null;
    const changed = new Set(notAsScanned);
    return {
      gone: new Set(demos.filter((_, i) => !found[i])),
      // Relocated during the look: the answer was about another file.
      usable: demos.filter((d, i) => d.path === paths[i] && !changed.has(d.path)),
    };
  }

  /** Whether nothing keeps `demo` in the queue, for findNow's options. */
  function mayLeave(demo, { added, late, setAside }) {
    if (demoJobOf(demo)) return false;
    const copiesOf = setAside.find(({ row }) => row === demo)?.copies ?? [];
    if (!allFound(demo, copiesOf)) return false;
    if (added?.has(demo)) return !(late && isHeld());
    return !isHeld() && !kept.has(demo.file_key);
  }

  /** The demos that can leave now, `{ plans, gone, gifts }`. `added` (a Set) asks
   *  only about a scan's demos and the copies of them; `late`: its scan is
   *  over, so they too stay while the project is held. `holders` is
   *  copyHolders' answer for the queue, when the caller has it, and `setAside`
   *  setAsideRows'. Those rows can leave only when the copies that get their
   *  set-aside work (`gifts`, giftsFor's) stay and have all of it. */
  async function findNow({ added = null, late = false, holders = copyHolders(getDemos()), setAside = [] } = {}) {
    const cutOffs = added ? cutOffCopies(getDemos(), added) : [];
    const copies = [
      ...cutOffs.flatMap(({ demo, wholes }) => [demo, ...wholes]),
      ...demosWithCopies(getDemos(), holders).filter((set) => !added || set.some((d) => added.has(d))).flat(),
      ...setAside.flatMap(({ copies: ofRow }) => ofRow.map(({ copy }) => copy)),
    ];
    if (copies.length === 0) return { plans: [], gone: new Set(), gifts: [] };
    const look = await lookOnDisk([...new Set([...copies, ...piecesOf(copies, getDemos())])]);
    if (!look) {
      log(S.DISK_UNREAD_LOG);
      return { plans: [], gone: new Set(), gifts: [] };
    }
    const queued = new Set(getDemos());
    const busy = look.usable.filter((d) => queued.has(d) && demoJobOf(d));
    if (busy.length > 0) log(S.busyStayLog(busy.map((d) => d.path)));
    const plans = findCoveredDemos(look.usable.filter((d) => queued.has(d)), {
      holders,
      gone: look.gone,
      added,
      mayLeave: (d) => mayLeave(d, { added, late, setAside }),
    });
    const there = new Set(look.usable.filter((d) => queued.has(d) && !look.gone.has(d)));
    plans.push(...cutOffPlans(cutOffs, plans, { holders, there, leaves: (d) => mayLeave(d, { added, late, setAside }) }));
    const leaving = new Set(plans.map((p) => p.demo));
    const gifts = giftsFor(setAside, plans, (d) => there.has(d) && !leaving.has(d));
    const hasPlace = (demo) => allFound(demo, gifts.filter((g) => g.row === demo));
    return { plans: plans.filter((p) => hasPlace(p.demo)), gone: look.gone, gifts };
  }

  /** The plans for the demos just added that are another cut off before its
   *  end (cutOffCopies') and have no other plan, `cutOff` set. Each goes when
   *  the whole one, or the copy that one leaves for, has all its highlights. */
  function cutOffPlans(cutOffs, plans, { holders, there, leaves }) {
    const planOf = new Map(plans.map((p) => [p.demo, p]));
    const isKeeper = (demo) => plans.some((p) => p.keepers.includes(demo));
    return cutOffs.filter(({ demo }) => there.has(demo) && !planOf.has(demo) && leaves(demo) && !isKeeper(demo))
      .flatMap(({ demo, wholes }) => {
        const [plan] = wholes.filter((d) => there.has(d)).flatMap((whole) => {
          const keepers = planOf.get(whole)?.keepers ?? [whole];
          const moves = cutOffMoves(demo, keepers, holders);
          return moves ? [{ demo, keepers, moves, cutOff: true }] : [];
        });
        return plan ? [plan] : [];
      });
  }

  /** Moves one highlight's work. `savedParts`: the parts of the staying
   *  highlight's work that were only just brought in, which the project's work
   *  replaces (moveWorkOverSaved's), or null. `unanswered`: moveWork's. Returns
   *  moveWork's answer with the log lines for what was dropped or replaced. */
  function moveOne({ from, to, keeper, at }, demo, { savedParts, unanswered }) {
    const work = workText(from);
    const result = savedParts ? moveWorkOverSaved(from, to, at, { unanswered, savedParts }) : moveWork(from, to, at, { unanswered });
    const { behind, gaveWay, overruled, moved, clip, clipDiffers } = result;
    const who = [clockRound(highlightStartSeconds(from, demo.tickrate)), from.target_player || '', fileNameOf(keeper.path)];
    const lines = [];
    if (behind.length > 0) lines.push(S.behindLog(...who, behind, work));
    if (overruled) lines.push(S.overruledLog(...who, { ...overruled, now: to.status, clip: moved.includes(WORK.RANGE) ? clip : null }));
    if (clipDiffers) lines.push(S.clipRangeBehindLog(...who, clip));
    if (gaveWay) lines.push(S.savedGaveWayLog(...who, gaveWay.parts, workText(gaveWay.saved)));
    return { ...result, lines };
  }

  /** Moves one leaving demo's work. `added`: the scan's demos, if one asked;
   *  `claimed`: the staying highlights that a project demo's work already
   *  reached in this pass; `stillSaved`: for each highlight of a demo just added
   *  that it met, the parts still there of marks just brought in, which the
   *  next copy's work replaces too; `differing`: differingMarks' answer, each logged
   *  with the first demo it is of (`differ`, how many). Returns on how many
   *  highlights some moved (`moved`), some stayed behind (`keptOut`) and a
   *  status replaced the staying one's (`overruled`), moveOne's log lines
   *  (`workLines`), whether a captured take now points at the staying copy
   *  (`takesMoved`), and whether that copy took its place in a demo group (`inGroup`). */
  function movePlan({ demo, keepers, moves }, added, { claimed, stillSaved, differing }) {
    const worked = moves.filter((m) => hasWork(m.from));
    const results = worked.map((m) => {
      const ontoNew = !!added && !added.has(demo) && added.has(m.keeper);
      const savedParts = ontoNew ? stillSaved.get(m.to) ?? (isBroughtIn(m.to) ? SAVED_WORK : null) : null;
      const [hadWork, broughtIn] = [hasWork(m.to), isBroughtIn(m.from)];
      const result = moveOne(m, demo, { savedParts, unanswered: differing.has(m.to) });
      if (ontoNew) stillSaved.set(m.to, result.stillSaved ?? new Set());
      if (ontoNew && result.moved.some((part) => SAVED_PARTS.has(part))) claimed.add(m.to);
      if (added?.has(demo) && broughtIn && !hadWork && result.moved.length > 0) savedOnly.add(m.to);
      return result;
    });
    const differ = moves.filter((m) => differing.get(m.to)?.[0].demo === demo);
    const takesMoved = renameUidsInTakeIndex(getTakeIndex(), movedUids(demo, moves));
    const inGroup = keepers.length === 1 && replaceInGroup(demo, keepers[0]) === true;
    onMoved(worked.map((m) => m.to));
    return {
      moved: results.filter((r) => r.moved.length > 0).length,
      keptOut: results.filter((r) => r.behind.length > 0).length,
      overruled: results.filter((r) => r.overruled).length,
      differ: differ.length,
      workLines: [
        ...results.flatMap((r) => r.lines),
        ...differ.map((m) => S.marksDifferLog(clockRound(highlightStartSeconds(m.from, demo.tickrate)), m.from.target_player || '', fileNameOf(m.keeper.path),
          differing.get(m.to).map((g) => ({ name: fileNameOf(g.demo.path), mark: g.mark })))),
      ],
      takesMoved,
      inGroup,
    };
  }

  /** Takes the plans' demos out of the queue, their work moved first. The
   *  other rows keep their ticks, and a ticked row's passes to its copy.
   *  Returns the plans, each with movePlan's counts and lines, and adds to
   *  `claimed` (movePlan's). */
  function takeOut(plans, added = null, claimed = new Set()) {
    const differing = differingMarks(plans, {
      // Marks brought in with a demo just added give way to the project's (movePlan's `savedParts`).
      hasOwnMark: ({ to, keeper }, demo) => !!to.curation && !(!!added && added.has(keeper) && !added.has(demo) && isBroughtIn(to)),
      counts: ({ from }, demo) => !(added?.has(demo) && isBroughtIn(from)),
    });
    // The work of demos already in the project first: marks a demo just added
    // brought in from the saved ones must not reach the staying copy ahead of it.
    const inOrder = [...plans].sort((a, b) => Number(!!added?.has(a.demo)) - Number(!!added?.has(b.demo)));
    const pass = { claimed, stillSaved: new Map(), differing };
    const moved = new Map(inOrder.map((plan) => [plan, movePlan(plan, added, pass)]));
    const done = plans.map((plan) => ({ ...plan, ...moved.get(plan) }));
    const keepersOf = new Map(plans.map((p) => [p.demo.path, p.keepers.map((k) => k.path)]));
    const ticked = new Set(checkedRows.get().flatMap((path) => keepersOf.get(path) ?? [path]));
    const leaving = new Set(plans.map((p) => p.demo));
    replaceDemos(getDemos().filter((d) => !leaving.has(d)));
    checkedRows.set([...ticked]);
    return done;
  }

  function logLeft(plans, line) {
    plans.forEach((plan) => {
      const { keepers } = namesFor(plan);
      log(line(plan.demo.path, plan.demo.streaks.length, keepers, plan.moved));
      plan.workLines.forEach((text) => log(text));
    });
  }

  /** The rows that hold set-aside work and have a copy among `added`, each
   *  with every copy of it in the queue and which of those highlights that
   *  one has: `[{ row, copies: [{ copy, found }] }]`. A copy has the row's
   *  size and start, or those of the file the work was made on (another demo
   *  can have taken that one's place since), or shares a highlight with the
   *  row (a file cut short has another size). */
  function setAsideRows(added, holders) {
    const rows = getDemos().filter((d) => highlightsSetAside(d).length > 0 && !added.has(d));
    if (rows.length === 0) return [];
    const sets = demosWithCopies(getDemos(), holders);
    const madeOn = new Map(rows.map((row) => [row, new Set(highlightsSetAside(row).map((s) => s.source_key).filter(Boolean))]));
    const isCopy = (d, row) => d !== row
      && ((!!d.file_key && (d.file_key === row.file_key || madeOn.get(row).has(d.file_key))) || sets.some((set) => set.includes(d) && set.includes(row)));
    return rows.map((row) => ({
      row,
      copies: getDemos().filter((d) => isCopy(d, row)).map((copy) => ({ copy, found: setAsideFoundIn(row, copy) })),
    })).filter(({ copies }) => copies.some(({ copy }) => added.has(copy)));
  }

  /** Which copy gets each row's set-aside work, once it is known what leaves:
   *  one that stays and has some of it, undamaged before damaged, then the
   *  one with the most of it, then the one the row's own work goes to. Work
   *  made on several demos, at the row's path in turn, goes to one for each.
   *  `[{ row, copy, found }]`. */
  function giftsFor(setAside, plans, stays) {
    return setAside.filter(({ row }) => getDemos().includes(row)).flatMap(({ row, copies }) => {
      const plan = plans.find((p) => p.demo === row);
      const gifts = [];
      let left = highlightsSetAside(row);
      for (;;) {
        const [best] = copies.filter(({ copy }) => stays(copy))
          .map(({ copy, found }) => ({ row, copy, found: new Set(left.filter((s) => found.has(s))) }))
          .filter(({ found }) => found.size > 0)
          .sort((a, b) => first((c) => !c.copy.damage)(a, b) || (b.found.size - a.found.size) || first((c) => !!plan?.keepers.includes(c.copy))(a, b));
        if (!best) return gifts;
        gifts.push(best);
        const settled = new Set([...best.found].map((s) => s.source_key));
        left = left.filter((s) => !settled.has(s.source_key));
      }
    });
  }

  /** Moves the work set aside with `row` onto `copy` (#1972), after the row's
   *  own work if the row left. Marks brought in from the saved ones as `copy`
   *  was added, there or with a new copy that left for it, give way to it, as to a row's own work (movePlan, whose
   *  `claimed` it shares). When the work that came first, the row's own or
   *  set aside, had no mark or Kill Range, the saved one filled that in and
   *  stays. Returns whether any work moved. */
  function giveBackSetAside({ row, copy }, added, claimed, { say = toast } = {}) {
    const { name, keepers: [copyName] } = namesFor({ demo: row, keepers: [copy] });
    if (getDemos().includes(row) && (isHeld() || demoJobOf(row))) {
      log(S.setAsideInUseLog(name, copyName));
      return false;
    }
    const result = matchSetAside(row, copy);
    const found = [...result.carried, ...result.joined];
    if (found.length > 0) {
      renameUidsInTakeIndex(getTakeIndex(), applyRescanWork(row, result, {
        isSaved: (to) => added.has(copy) && !claimed.has(to) && (isBroughtIn(to) || savedOnly.has(to)),
      }));
      keepSetAside(row, result.setAside);
      found.forEach((c) => claimed.add(c.to));
      onMoved(found.map((c) => c.to));
      markDirty();
      say(S.setAsideMovedToast(found.length, name, copyName, gaveWayCount(result)), 'info', NAMES_TOAST_MS);
    }
    log(S.setAsideMovedLog(found.length, name, copyName, result.setAside.length));
    workLossLines(row, { ...result, uncarried: [] }, { narrowed: STRINGS.MAIN.rescanNarrowedLog }).forEach((line) => log(line));
    return found.length > 0;
  }

  /** Says which demos just added start the same as another in the queue and
   *  end differently (#1972), or differ in between (#1584): one of the two is a damaged copy, and both have
   *  a row since the scan can't tell which. Two the scan read as damaged say
   *  so on their rows. */
  function sayWhichMayBeDamaged(added) {
    const queue = getDemos();
    const pairs = [];
    queue.forEach((demo, i) => {
      if (!added.has(demo) || demo.damage) return;
      const other = queue.find((d, j) => (added.has(d) ? j < i : true) && eitherIsDamaged(d, demo));
      if (other) pairs.push({ ...namesFor({ demo, keepers: [other] }), endAlike: !endsDiffer(other, demo) });
    });
    if (pairs.length === 0) return;
    pairs.forEach(({ name, keepers, endAlike }) => log(S.eitherDamagedLog(name, keepers[0], endAlike)));
    toast(S.eitherDamagedToast(pairs), 'warning', NAMES_TOAST_MS);
  }

  async function settleNow(demos, { late = false, takeBackMarks } = {}) {
    const startedAt = now();
    const added = new Set(demos);
    const holders = copyHolders(getDemos());
    // From here in one turn, so no row can change between what was found and what is done.
    const { plans, gifts } = await findNow({ added, late, holders, setAside: setAsideRows(added, holders) });
    const claimed = new Set();
    const settled = settlePlans(plans, { added, claimed, startedAt, takeBackMarks });
    const given = gifts.filter((gift) => giveBackSetAside(gift, added, claimed));
    sayWhichMayBeDamaged(added);
    if (given.length > 0) {
      const shared = demosWithCopies(getDemos(), holders).filter((set) => given.some(({ copy }) => set.includes(copy)));
      const changed = new Set([...given.flatMap(({ row, copy }) => [row, copy]), ...shared.flat()]);
      // Which highlights repeat another is worked out once a turn
      // (queue_same_highlights.js), so this one's answer may lack a later gift.
      await null;
      redrawDemos([...changed]);
    }
    return settled;
  }

  /** Takes out what findNow said can leave, and says so. */
  function settlePlans(plans, { added, claimed, startedAt, takeBackMarks = () => {} }) {
    if (plans.length === 0) return { leftOut: [], replaced: [] };
    const done = takeOut(plans, added, claimed);
    const leftOut = done.filter((p) => added.has(p.demo));
    const replaced = done.filter((p) => !added.has(p.demo));
    // The project is as it was before the scan: its mark and takeOut's go.
    const unchanged = replaced.length === 0 && leftOut.length === added.size
      && leftOut.every((p) => p.moved === 0 && !p.takesMoved);
    if (unchanged) takeBackMarks(TAKE_OUT_MARKS);
    log(S.settledLog(leftOut.length, replaced.length, now() - startedAt));
    const cutOff = leftOut.filter((p) => p.cutOff);
    const covered = leftOut.filter((p) => !p.cutOff);
    if (cutOff.length > 0) log(S.cutOffLog(cutOff.map(namesFor)));
    cutOff.forEach((p) => p.workLines.forEach((text) => log(text)));
    logLeft(covered.slice(0, LEFT_OUT_LINES_MAX), S.leftOutLog);
    // Past the cap the names share a line (a demo with no row is named
    // nowhere else), and work kept out or replaced still gets a line each.
    const rest = covered.slice(LEFT_OUT_LINES_MAX);
    if (rest.length > 0) log(S.leftOutRestLog(rest.map(namesFor)));
    rest.forEach((p) => p.workLines.forEach((text) => log(text)));
    logLeft(replaced, S.replacedLog);
    if (cutOff.length > 0) toast(S.cutOffToast(cutOff.map(namesFor), workTotals(cutOff)), 'info', NAMES_TOAST_MS);
    if (covered.length > 0) toast(S.leftOutToast(covered.map(namesFor), workTotals(covered)), 'info', NAMES_TOAST_MS);
    if (replaced.length > 0) toast(S.replacedToast(replaced.map(namesFor), workTotals(replaced)), 'info', NAMES_TOAST_MS);
    return { leftOut, replaced };
  }

  /**
   * Run by a scan once its demos (`added`, those new to the queue) are in it:
   * leaves out the covered ones and replaces the ones they cover. Resolves
   * `{ leftOut, replaced }`, findCoveredDemos' entries. While the user is
   * asked about a new demo's saved marks it resolves with neither, and the
   * same is done after the answer. `takeBackMarks(n)` is called when the
   * project ends up as it was before the scan, with how many times this
   * marked it unsaved itself.
   */
  async function settleAdded(added, { takeBackMarks } = {}) {
    const asking = await lookedUp();
    if (!asking) return settleNow(added, { takeBackMarks });
    noteSettling(asking.answered
      .then(() => settleNow(added, { late: true, takeBackMarks }))
      .then(({ leftOut, replaced }) => { if (leftOut.length + replaced.length > 0) regroupMatches(); })
      .catch((err) => log(S.failedLog(err))));
    return { leftOut: [], replaced: [] };
  }

  function keepCopies(plans, said = S.KEPT_TOAST) {
    plans.forEach((p) => kept.add(p.demo.file_key));
    log(S.keptLog(plans.length));
    toast(said, 'info');
    // Saved with the project on its own, so the answer isn't a change the
    // user is asked to save when they close it.
    return saveIfOnlyChange(async () => markDirty());
  }

  /** The question a project's opening asks about the copies in it. */
  async function offerOnOpen() {
    const startedAt = now();
    const holders = copyHolders(getDemos());
    if (holders.size === 0) return;
    if (isHeld()) {
      log(S.HELD_LOG);
      return;
    }
    const job = progress.begin({ text: S.LOOKING });
    let found;
    try {
      found = await findNow({ holders });
    } finally {
      progress.end(job);
    }
    const { plans, gone } = found;
    if (plans.length === 0) return;
    log(S.offerLog(plans.length, now() - startedAt));
    const leaving = new Set(plans.map((p) => p.demo));
    const stillQueued = () => {
      const queued = new Set(getDemos());
      return plans.filter((p) => queued.has(p.demo));
    };
    const yes = await ask(S.offerMessage(plans.length), {
      title: S.OFFER_TITLE,
      confirmLabel: S.OFFER_REMOVE,
      cancelLabel: S.OFFER_KEEP,
      details: plans.map((p) => offerEntry(p, gone)),
      footer: S.OFFER_FOOTER,
    }, { stillWanted: () => stillQueued().length > 0 });
    // Another project can be opened over the question: the answer is about
    // demos that are no longer there, and must not be saved in that one.
    const asked = stillQueued();
    if (asked.length === 0) {
      log(S.OFFER_STALE_LOG);
      return;
    }
    if (!yes) {
      await keepCopies(asked);
      return;
    }
    // Looked at again: files and rows can change while the question is open.
    const again = (await findNow()).plans.filter((p) => leaving.has(p.demo));
    if (isHeld()) {
      log(S.HELD_AFTER_YES_LOG);
      toast(S.HELD_TOAST, 'info', NAMES_TOAST_MS);
      return;
    }
    if (again.length < plans.length) log(S.offerChangedLog(plans.length - again.length));
    if (again.length === 0) {
      toast(S.OFFER_NOTHING_TOAST, 'info');
      return;
    }
    const done = takeOut(again);
    logLeft(done, S.removedLog);
    toast(S.removedToast(done.length, workTotals(done)), 'success', NAMES_TOAST_MS);
    regroupMatches();
  }

  const { betterOf, switchCopy, isSwitching } = createCopySwitch({
    getDemos, replaceDemos, getTakeIndex, isHeld, replaceInGroup, openDemo, checkedRows, onMoved, regroupMatches, toast, log,
    isKept: (demo) => !!demo.file_key && kept.has(demo.file_key), lookOnDisk, takeOut, giveBackSetAside, workTotals, outside, scan, isBroughtIn, lookedUp,
  });

  return {
    settleAdded: noted(settleAdded),
    /** Resolves once the demos just added are settled: which stay is known then. */
    settled: () => settling,
    offerOnOpen,
    betterOf,
    // A better copy from outside the project is added, and may not stay.
    switchCopy: noted(switchCopy),
    isSwitching,
    opened: outside.opened,
    onOutsideChange: outside.onChange,
    /** Keeps `demo` though the project has a better copy: it isn't said again. */
    keepCopy(demo) {
      const saved = keepCopies([{ demo }], S.KEPT_ONE_TOAST);
      redrawDemos([demo]);
      return saved;
    },
    /** The kept copies still in the queue, for the project file; undefined when none. */
    getKept() {
      const keys = getDemos().map((d) => d.file_key).filter((key) => key && kept.has(key));
      return keys.length > 0 ? keys : undefined;
    },
    /** A loaded project's kept copies (`keptCopies`); anything else reads as none. */
    setKept(raw) {
      kept = new Set(Array.isArray(raw) ? raw.filter((key) => typeof key === 'string') : []);
    },
  };
}
