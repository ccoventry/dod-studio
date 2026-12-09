// queue_covered_demos.js
// One copy of each recording in the project (#1963): takes out the demos
// whose highlights are all in another copy that stays (covered_demos.js) and
// moves their work to it (covered_demo_work.js). Twice:
// - after a scan the user started (settleAdded): a demo just added that is
//   covered doesn't get a row, and one that covers a demo already in the
//   project takes its place;
// - when a project opens (offerOnOpen): the copies already in it are listed
//   and go only on a yes. A no is kept in the project (`keptCopies`, the
//   demos' file keys), so those aren't asked about again, nor replaced by a scan.
//
// Only rows leave the queue: no file on disk is touched. A demo already in
// the project stays while something may still send work for its highlights
// by id: a running batch, one being caught up on, or a review in the game.
//
// The files are looked at first: a copy that is gone or was replaced on disk
// holds nothing, whatever its row says. The queue can change during that look,
// so what leaves is worked out after it, and done in the same turn.

import { changedDemos, filesExist, logFrontendEvent } from './ipc_bridge.js';
import { demosWithCopies, findCoveredDemos, laterMapsWithoutPiece } from './covered_demos.js';
import { movedUids, moveWork } from './covered_demo_work.js';
import { hasWork, workText } from './split_carry.js';
import { renameUidsInTakeIndex } from './take_index.js';
import { queueProgress } from './queue_progress.js';
import { highlightStartSeconds } from './highlight_time.js';
import { clockRound } from './time_format.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.COVERED_DEMOS;

/** How long the messages naming the demos stay up. */
const NAMES_TOAST_MS = 12000;

/** Demos a scan left out that get a log line each; the rest are counted. */
export const LEFT_OUT_LINES_MAX = 20;

/** `demo`'s and its keepers' names for a message: file names, with the
 *  folder added when a copy has the same name. */
function namesFor({ demo, keepers }) {
  const own = fileNameOf(demo.path);
  const clash = keepers.some((k) => fileNameOf(k.path).toLowerCase() === own.toLowerCase());
  const name = (d) => (clash ? `${fileNameOf(d.path)} (${shortFolder(folderOf(d.path))})` : fileNameOf(d.path));
  return { name: name(demo), keepers: keepers.map(name) };
}

/** One line of the question: the copy, then which demo has its highlights
 *  and anything the user should know before it goes. */
function offerEntry(plan, { gone, demos }) {
  const { demo } = plan;
  const { keepers } = namesFor(plan);
  const notes = [S.offerHeldIn(demo.streaks.length, keepers)];
  if (gone.has(demo)) notes.push(S.OFFER_FILE_MISSING);
  const maps = laterMapsWithoutPiece(demo, demos);
  if (maps.length > 0) notes.push(S.offerLaterMaps(maps));
  notes.push(shortFolder(folderOf(demo.path)));
  return { primary: fileNameOf(demo.path), secondary: notes.join(' · '), title: demo.path };
}

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, replaceDemos(demos) queue_state.js's replace (it
 *   redraws and marks the project unsaved), getTakeIndex();
 *   lookedUp() review_library.js's, so a demo's saved marks are on it first;
 *   isHeld() whether a batch or a review may still name highlights by id;
 *   replaceInGroup(gone, replacement) demo_groups.js's replacePart;
 *   checkedRows `{ get, set }`, the paths of the ticked rows;
 *   onMoved(streaks) redraws highlights whose Kill Range may have changed;
 *   regroupMatches() after demos left; markDirty(); and
 *   saveIfOnlyChange(change) project_session.js's, for a no.
 *   `disk`, `ask`, `toast`, `log`, `now` and `progress` are for tests.
 */
export function createQueueCoveredDemos({
  getDemos,
  replaceDemos,
  getTakeIndex,
  lookedUp = async () => null,
  isHeld = () => false,
  replaceInGroup = () => {},
  checkedRows = { get: () => [], set: () => {} },
  onMoved = () => {},
  regroupMatches = () => {},
  markDirty = () => {},
  saveIfOnlyChange = async (change) => change(),
  disk = { exist: filesExist, changed: changedDemos },
  ask = themedConfirm,
  toast = showToast,
  log = logFrontendEvent,
  now = () => Date.now(),
  progress = queueProgress(),
}) {
  // The file keys of the copies the user chose to keep.
  let kept = new Set();

  /** Which of `demos` are gone from disk, and which can be trusted to be the
   *  files that were scanned. Null when the disk couldn't be asked. */
  async function lookOnDisk(demos) {
    const paths = demos.map((d) => d.path);
    const found = await disk.exist(paths);
    if (!Array.isArray(found)) return null;
    const there = demos.filter((_, i) => found[i]);
    const changed = new Set(await disk.changed(there.map((d) => ({ path: d.path, file_key: d.file_key }))));
    return {
      gone: new Set(demos.filter((_, i) => !found[i])),
      // Relocated during the look: the answer was about another file.
      usable: demos.filter((d, i) => d.path === paths[i] && !changed.has(d.path)),
    };
  }

  /** The demos that can leave now, `{ plans, gone }`. `added` (a Set) asks
   *  only about a scan's demos and the copies of them. */
  async function findNow(added = null) {
    const demos = demosWithCopies(getDemos()).filter((set) => !added || set.some((d) => added.has(d))).flat();
    if (demos.length === 0) return { plans: [], gone: new Set() };
    const look = await lookOnDisk(demos);
    if (!look) {
      log(S.DISK_UNREAD_LOG);
      return { plans: [], gone: new Set() };
    }
    const queued = new Set(getDemos());
    const plans = findCoveredDemos(look.usable.filter((d) => queued.has(d)), {
      gone: look.gone,
      added,
      mayLeave: (d) => added?.has(d) || (!isHeld() && !kept.has(d.file_key)),
    });
    return { plans, gone: look.gone };
  }

  /** Moves one leaving demo's work. Returns how many highlights had some,
   *  and a log line for each whose work was partly kept out. */
  function movePlan({ demo, keepers, moves }) {
    const worked = moves.filter((m) => hasWork(m.from));
    const behindLines = worked.flatMap(({ from, to, keeper, at }) => {
      const behind = moveWork(from, to, at);
      if (behind.length === 0) return [];
      const time = clockRound(highlightStartSeconds(from, demo.tickrate));
      return [S.behindLog(time, from.target_player || '', fileNameOf(keeper.path), behind, workText(from))];
    });
    renameUidsInTakeIndex(getTakeIndex(), movedUids(demo, moves));
    if (keepers.length === 1) replaceInGroup(demo, keepers[0]);
    onMoved(worked.map((m) => m.to));
    return { worked: worked.length, behindLines };
  }

  /** Takes the plans' demos out of the queue, their work moved first. The
   *  other rows keep their ticks, and a ticked row's passes to its copy.
   *  Returns the plans, each with how many highlights had work. */
  function takeOut(plans) {
    const done = plans.map((plan) => ({ ...plan, ...movePlan(plan) }));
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
      log(line(plan.demo.path, plan.demo.streaks.length, keepers, plan.worked));
      plan.behindLines.forEach((text) => log(text));
    });
  }

  async function settleNow(added) {
    const startedAt = now();
    const { plans } = await findNow(new Set(added));
    if (plans.length === 0) return { leftOut: [], replaced: [] };
    const done = takeOut(plans);
    const wasAdded = new Set(added);
    const leftOut = done.filter((p) => wasAdded.has(p.demo));
    const replaced = done.filter((p) => !wasAdded.has(p.demo));
    log(S.settledLog(leftOut.length, replaced.length, now() - startedAt));
    logLeft(leftOut.slice(0, LEFT_OUT_LINES_MAX), S.leftOutLog);
    // Past the cap only the lines about work kept out are logged: those
    // are never just counted.
    leftOut.slice(LEFT_OUT_LINES_MAX).forEach((p) => p.behindLines.forEach((text) => log(text)));
    logLeft(replaced, S.replacedLog);
    if (leftOut.length > 0) toast(S.leftOutToast(leftOut.map(namesFor)), 'info', NAMES_TOAST_MS);
    if (replaced.length > 0) {
      toast(S.replacedToast(replaced.map(namesFor), replaced.some((p) => p.worked > 0)), 'info', NAMES_TOAST_MS);
    }
    return { leftOut, replaced };
  }

  /**
   * Run by a scan once its demos (`added`, those new to the queue) are in it:
   * leaves out the covered ones and replaces the ones they cover. Resolves
   * `{ leftOut, replaced }`, findCoveredDemos' entries. While the user is
   * asked about a new demo's saved marks it resolves with neither, and the
   * same is done after the answer.
   */
  async function settleAdded(added) {
    const asking = await lookedUp();
    if (!asking) return settleNow(added);
    asking.answered
      .then(() => settleNow(added))
      .then(({ leftOut, replaced }) => { if (leftOut.length + replaced.length > 0) regroupMatches(); })
      .catch((err) => log(S.failedLog(err)));
    return { leftOut: [], replaced: [] };
  }

  function keepCopies(plans) {
    plans.forEach((p) => kept.add(p.demo.file_key));
    log(S.keptLog(plans.length));
    toast(S.KEPT_TOAST, 'info');
    // Saved with the project on its own, so the answer isn't a change the
    // user is asked to save when they close it.
    return saveIfOnlyChange(async () => markDirty());
  }

  /** The question a project's opening asks about the copies in it. */
  async function offerOnOpen() {
    if (demosWithCopies(getDemos()).length === 0) return;
    if (isHeld()) {
      log(S.HELD_LOG);
      return;
    }
    const startedAt = now();
    const job = progress.begin({ text: S.LOOKING });
    let found;
    try {
      found = await findNow();
    } finally {
      progress.end(job);
    }
    const { plans, gone } = found;
    if (plans.length === 0) return;
    log(S.offerLog(plans.length, now() - startedAt));
    const leaving = new Set(plans.map((p) => p.demo));
    const staying = getDemos().filter((d) => !leaving.has(d));
    const yes = await ask(S.offerMessage(plans.length), {
      title: S.OFFER_TITLE,
      confirmLabel: S.OFFER_REMOVE,
      cancelLabel: S.OFFER_KEEP,
      details: plans.map((p) => offerEntry(p, { gone, demos: staying })),
      footer: S.OFFER_FOOTER,
    });
    if (!yes) {
      await keepCopies(plans);
      return;
    }
    // Looked at again: files and rows can change while the question is open.
    const again = (await findNow()).plans.filter((p) => leaving.has(p.demo));
    if (again.length < plans.length) log(S.offerChangedLog(plans.length - again.length));
    if (again.length === 0) {
      toast(S.OFFER_NOTHING_TOAST, 'info');
      return;
    }
    const done = takeOut(again);
    logLeft(done, S.removedLog);
    toast(S.removedToast(done.length), 'success', NAMES_TOAST_MS);
    regroupMatches();
  }

  return {
    settleAdded,
    offerOnOpen,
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
