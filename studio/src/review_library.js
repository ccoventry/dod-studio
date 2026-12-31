// review_library.js
// The review library (#848): every highlight's Review mark, note and Kill
// Range, saved outside the project file (review_library.rs keeps it in the
// app data folder), so a review with no project open isn't lost, and a
// project that adds the demo later can bring the marks in.
//
// Saving: every change that marks the project dirty also runs sync(), which
// compares each highlight's work with what it last saw and saves the ones
// that changed, a demo at a time, a moment after the last change. Marks made
// inside a project are saved too, so the library holds everything marked
// since it began (a loaded project's marks are not written, see noteLoaded());
// the latest mark of a highlight wins. A write that fails is queued again for
// the next change. The last one, as Studio closes, has no next change: it
// tries again a few times, then says what isn't saved and asks before Studio
// goes on without it, or stays open (#2439). Two
// queued copies of one file share their saved marks: one cleared on a copy goes
// once no other copy has one there.
//
// Bringing in: a demo sync() hasn't seen before (one a scan just added) is
// looked up by its contents (`source_key`, size + head hash), so a moved,
// renamed or copied demo still matches. Its saved highlights are found again
// by their kills, as a rescan carries work (rescan_carry.js), so a change to
// highlight detection doesn't lose them. Only highlights with no work of
// their own get them. With no project file open they come in at once (they
// are the user's own marks for this queue); with one open the user is
// asked first. A loaded project's demos are only noted (noteLoaded()): the
// project already holds what it wants. A rescan replaces each demo with a
// new object at the same path (#1663): that is the same demo, whose work the
// rescan carries itself (rescan_carry.js), so it is noted, not looked up.
// While Rescan Recent Sessions opens projects in the background, nothing is
// looked up at all: a question would open over a session the user isn't
// looking at, and could outlive it.

import { reviewLibraryGet, reviewLibraryUpdate, logFrontendEvent } from './ipc_bridge.js';
import { tagKindsOf } from './likely_keeps.js';
import { matchRescanHighlights } from './rescan_carry.js';
import { applyCarriedWork, hasWork } from './split_carry.js';
import { isRangeModified } from './take_index.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { isThemedConfirmOpen, themedConfirm } from './themed_confirm.js';
import { confirmInTurn, waitMs } from './themed_confirm_turn.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** How long after the last change the library is written. */
const SAVE_DELAY_MS = 400;
/** The waits before each further try of a last save that failed: a virus
 *  scanner or a backup that has the file open lets go of it in moments. */
const RETRY_WAITS_MS = [250, 750];
/** The saving message goes when the tries end, not by itself before that. */
const SAVING_TOAST_MS = 60000;

/** The answers to the question about marks the last save couldn't write. */
export const UNSAVED_ANSWER = Object.freeze({ TRY_AGAIN: 'try_again', GO_ON: 'go_on', KEEP_OPEN: 'keep_open' });

/** The demo's contents key, the same on every highlight a scan made. */
export function demoKey(demo) {
  return (demo?.streaks || []).find((s) => s.source_key)?.source_key || null;
}

/** What tells two scans of one path apart: the highlights' contents key,
 *  and the demo's own file key, which a demo with no highlights still has. */
function contentKeys(demo) {
  return { key: demoKey(demo), fileKey: demo?.file_key || null };
}

/** Whether two scans at one path read the same file: compared by whichever
 *  key both have, and the same when neither pair can tell (an older scan). */
function sameContents(a, b) {
  if (a.key && b.key) return a.key === b.key;
  if (a.fileKey && b.fileKey) return a.fileKey === b.fileKey;
  return true;
}

/** A highlight's id within its demo: player slot and first/last kill tick
 *  (take_index.js's uid without the path, which differs between copies). */
export function highlightId(streak) {
  const kills = streak.kills || [];
  const first = kills.length ? kills[0][0] : streak.start_tick;
  const last = kills.length ? kills[kills.length - 1][0] : streak.end_tick;
  return `${streak.player_index}#${first}#${last}`;
}

/** True when the highlight has work the library keeps: a mark, a note or a
 *  narrowed Kill Range. Status, ticks and clip names stay in the project. */
function hasLibraryWork(streak) {
  return !!streak.curation || !!(streak.notes && streak.notes.trim()) || isRangeModified(streak);
}

/** The saved form of a highlight: its work, and what finds it again by its
 *  kills (split_carry.js's matcher), or null when it has no work. */
export function libraryEntry(streak) {
  if (!hasLibraryWork(streak)) return null;
  const last = Math.max((streak.kills || []).length - 1, 0);
  const entry = {
    player_index: streak.player_index,
    kills: streak.kills || [],
    start_index: streak.start_index ?? 0,
    end_index: streak.end_index ?? last,
  };
  if (streak.steam_id) entry.steam_id = streak.steam_id;
  if (streak.target_player) entry.target_player = streak.target_player;
  if (streak.victims) entry.victims = streak.victims;
  if (streak.curation) entry.curation = streak.curation;
  if (streak.notes && streak.notes.trim()) entry.notes = streak.notes;
  // What its kills don't say by themselves, for Likely Keeps to learn from once the demo is gone.
  const tagKinds = tagKindsOf(streak);
  if (tagKinds) entry.tag_kinds = tagKinds;
  return entry;
}

/** What sync() compares: the library's part of a highlight's work. */
export function workSignature(streak) {
  const entry = libraryEntry(streak);
  return entry ? JSON.stringify([entry.curation, entry.notes, entry.start_index, entry.end_index]) : '';
}

/**
 * Finds `saved` (a library demo, `{ highlights: { id: entry } }`) on
 * `demo`'s highlights. Pure. Returns the carries (rescan_carry.js's shape)
 * onto highlights that have no work yet: the demo's own work always wins.
 */
export function matchSavedMarks(saved, demo) {
  const previous = { path: demo.path, streaks: Object.values(saved?.highlights || {}).map((e) => ({ ...e })) };
  const result = matchRescanHighlights(previous, demo);
  return { previous, carried: result.carried.filter((c) => !hasWork(c.to)) };
}

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, hasProjectFile() whether a project file is open,
 *   and onBroughtIn(streaks) to redraw those highlights and the queue;
 *   settled() resolves once it is known which of the demos just added stay
 *   (queue_covered_demos.js): the message about their marks waits for it.
 *   `bridge`, `ask`, `askUnsaved` and the waits are for tests.
 */
export function createReviewLibrary({
  getDemos,
  hasProjectFile = () => false,
  onBroughtIn = () => {},
  settled = null,
  bridge = { get: reviewLibraryGet, update: reviewLibraryUpdate },
  ask = askToBringIn,
  askUnsaved = askAboutUnsaved,
  saveDelayMs = SAVE_DELAY_MS,
  retryWaitsMs = RETRY_WAITS_MS,
  isQuiet = () => false,
  log = logFrontendEvent,
}) {
  const seenDemos = new WeakSet();
  const signatures = new WeakMap();
  // source_key -> { name, changes: Map(id -> streak) }, not yet written. The
  // streak, not its entry: the entry is taken as it is written, so a write
  // tried again after a failure never puts back an older mark.
  const pending = new Map();
  let timer = null;
  // The writes under way, one after another: a batch that started later must
  // not land before, and then under, an older one.
  let writing = Promise.resolve();
  // The last save under way: a second close (the title bar's X clicked again)
  // waits for the same one, and so takes the same answer.
  let lastSave = null;
  // The highlights the user went on without, each with its work as it was then:
  // a close that comes back to them doesn't ask about the same ones twice.
  const leftUnsaved = new WeakMap();
  // Why the newest batch wasn't all written, or null when it was.
  let lastFailure = null;
  // The lookups under way: `read` settles once the library was read and any
  // question about it is on screen, `done` once that is answered too.
  const lookups = new Set();
  // The highlights that got saved marks here, each with its work as it was then.
  const broughtIn = new WeakMap();
  // Each queued demo's contents keys by path, as of the last sync or load:
  // tells a rescanned demo (same path, same contents) from one just added.
  let queuedKeys = new Map();

  function rememberQueue() {
    queuedKeys = new Map(getDemos().map((d) => [d.path, contentKeys(d)]));
  }

  /** A demo object not seen before that stands in for one already queued. */
  function isRescanOf(demo) {
    return queuedKeys.has(demo.path) && sameContents(queuedKeys.get(demo.path), contentKeys(demo));
  }

  function note(demo) {
    seenDemos.add(demo);
    (demo.streaks || []).forEach((s) => signatures.set(s, workSignature(s)));
  }

  /** A loaded project's demos: noted as they are, nothing saved or offered. */
  function noteLoaded() {
    getDemos().forEach(note);
    rememberQueue();
  }

  function queueChange(key, name, id, streak) {
    if (!pending.has(key)) pending.set(key, { name, changes: new Map() });
    pending.get(key).changes.set(id, streak);
  }

  /** `streak`, or, once it has nothing to save, the same highlight in another queued copy
   *  of `demo`'s file that has: the two share one saved mark, and a switch between copies
   *  or its Undo (copy_switch.js) empties one of them and leaves the other as it was. */
  function workOfCopy(demo, id, streak) {
    if (hasLibraryWork(streak)) return streak;
    const copies = getDemos().filter((d) => d !== demo && demoKey(d) === demoKey(demo));
    return copies.flatMap((d) => d.streaks || []).find((s) => highlightId(s) === id && hasLibraryWork(s)) ?? streak;
  }

  /** Writes what changed now, after any write already under way. Resolves
   *  once it is on disk, or failed and is queued again. */
  function writeQueued() {
    if (timer) clearTimeout(timer);
    timer = null;
    const batch = [...pending];
    pending.clear();
    if (batch.length > 0) writing = writing.then(() => write(batch));
    return writing;
  }

  /** Never rejects: every later write waits on this one. */
  async function write(batch) {
    lastFailure = null;
    for (const [key, { name, changes }] of batch) {
      try {
        const entries = {};
        changes.forEach((streak, id) => { entries[id] = libraryEntry(streak); });
        await bridge.update(key, name, entries);
        changes.forEach((streak) => leftUnsaved.delete(streak));
      } catch (err) {
        // ipc_bridge has shown the error. Queued again, so the next change
        // or the close tries once more instead of dropping the marks.
        lastFailure = err;
        changes.forEach((streak, id) => queueChange(key, name, id, streak));
      }
    }
  }

  /** Writes until nothing is queued or being written, or a write fails: a mark
   *  made during a slow write is in a later one, which the timer started. */
  async function writeEverything() {
    let last;
    do {
      last = writeQueued();
      await last;
    } while (last !== writing || (pending.size > 0 && !lastFailure));
  }

  function showSaving() {
    return showToast(STRINGS.REVIEW.LIBRARY_SAVING_TOAST, 'info', SAVING_TOAST_MS);
  }

  /** Writes everything, trying again after a failure. Resolves whether it is
   *  all on disk. */
  async function writeWithRetries() {
    await writeEverything();
    if (pending.size === 0) return true;
    const toast = showSaving();
    for (const ms of retryWaitsMs) {
      await waitMs(ms);
      await writeEverything();
      if (pending.size === 0) break;
    }
    toast?.remove();
    return pending.size === 0;
  }

  /** The last save before Studio ends (close_guard.js). Nothing queued outlives
   *  the window, so a write that keeps failing is asked about. Resolves false
   *  when the user keeps Studio open instead, and otherwise true: everything is
   *  on disk, or they go on without it. */
  function flush() {
    lastSave ??= saveOrAsk().finally(() => { lastSave = null; });
    return lastSave;
  }

  async function saveOrAsk() {
    while (!(await writeWithRetries())) {
      if (queuedStreaks().every((s) => leftUnsaved.get(s) === workSignature(s))) return true;
      const answer = await askAboutQueued();
      if (answer === UNSAVED_ANSWER.GO_ON) return true;
      if (answer === UNSAVED_ANSWER.KEEP_OPEN) return false;
    }
    return true;
  }

  function queuedStreaks() {
    return [...pending.values()].flatMap(({ changes }) => [...changes.values()]);
  }

  /** Asks about what is still queued, and notes what the user goes on without. */
  async function askAboutQueued() {
    const failure = lastFailure;
    const answer = await askUnsaved(queuedStreaks().length, failure, () => pending.size > 0);
    if (answer !== UNSAVED_ANSWER.GO_ON) return answer;
    // Once more, and counted again: a mark made while it asked hasn't been
    // tried, and one of its writes may have saved them all.
    const toast = showSaving();
    await writeEverything();
    toast?.remove();
    const left = queuedStreaks();
    left.forEach((s) => leftUnsaved.set(s, workSignature(s)));
    if (left.length > 0) log(STRINGS.REVIEW.libraryLeftUnsavedLog(left.length, lastFailure ?? failure));
    return answer;
  }

  /** Saves the highlights whose work changed, and looks up demos not seen
   *  before. Returns the lookup's promise (for tests). */
  function sync() {
    const arrived = [];
    for (const demo of getDemos()) {
      if (!seenDemos.has(demo)) {
        note(demo);
        if (!isRescanOf(demo) && !isQuiet()) arrived.push(demo);
        continue;
      }
      const key = demoKey(demo);
      if (!key) continue;
      for (const streak of demo.streaks || []) {
        const signature = workSignature(streak);
        if (!signatures.has(streak)) {
          signatures.set(streak, signature);
          continue;
        }
        if (signatures.get(streak) === signature) continue;
        signatures.set(streak, signature);
        const id = highlightId(streak);
        queueChange(key, fileNameOf(demo.path), id, workOfCopy(demo, id, streak));
      }
    }
    rememberQueue();
    if (pending.size > 0) {
      if (timer) clearTimeout(timer);
      timer = setTimeout(writeQueued, saveDelayMs);
    }
    return arrived.length > 0 ? lookUp(arrived) : Promise.resolve(null);
  }

  function lookUp(demos) {
    const lookup = {};
    lookup.read = new Promise((resolve) => {
      lookup.done = bringIn(demos, resolve).finally(() => {
        lookups.delete(lookup);
        resolve();
      });
    });
    lookups.add(lookup);
    return lookup.done;
  }

  /**
   * Waits for the demos just added to have their saved marks, so nothing is
   * decided about them before (#1963). Resolves null once they do, or, when
   * the user is being asked first, `{ answered }`: a promise of the answer.
   */
  async function lookedUp() {
    await Promise.all([...lookups].map((l) => l.read));
    const asking = [...lookups].map((l) => l.done);
    return asking.length > 0 ? { answered: Promise.all(asking) } : null;
  }

  /** Whether a highlight's mark, note and Kill Range are just as the library
   *  brought them in: nobody has changed them since. */
  function isBroughtIn(streak) {
    return broughtIn.has(streak) && broughtIn.get(streak) === workSignature(streak);
  }

  async function bringIn(demos, onAsking) {
    const keyed = demos.filter(demoKey);
    if (keyed.length === 0) return null;
    let saved;
    try {
      saved = await bridge.get([...new Set(keyed.map(demoKey))]);
    } catch {
      return null;
    }
    // Demos taken out of the queue while the library was read are left out.
    const queued = new Set(getDemos());
    const plans = keyed
      .filter((demo) => queued.has(demo) && saved?.[demoKey(demo)])
      .map((demo) => ({ demo, ...matchSavedMarks(saved[demoKey(demo)], demo) }))
      .filter((p) => p.carried.length > 0);
    if (plans.length === 0) return null;
    const highlights = plans.reduce((n, p) => n + p.carried.length, 0);
    if (hasProjectFile()) {
      const answer = ask(plans, highlights, () => {
        const inQueue = new Set(getDemos());
        return plans.some((p) => inQueue.has(p.demo));
      });
      onAsking();
      if (!(await answer)) return { brought: 0, plans };
    }
    // Demos that left the queue while the question was open (another session
    // opened) are left out: their marks would go nowhere.
    const stillQueued = new Set(getDemos());
    const kept = plans.filter((p) => stillQueued.has(p.demo));
    if (kept.length < plans.length) log(STRINGS.REVIEW.libraryGoneLog(plans.length - kept.length));
    const changed = [];
    const got = [];
    kept.forEach(({ demo, previous, carried }) => {
      // Skips any highlight given work while the question was open.
      const still = carried.filter((c) => !hasWork(c.to));
      applyCarriedWork(previous, still);
      if (still.length > 0) got.push({ demo, highlights: still.length });
      still.forEach((c) => {
        signatures.set(c.to, workSignature(c.to));
        broughtIn.set(c.to, workSignature(c.to));
        changed.push(c.to);
      });
    });
    if (changed.length === 0) return { brought: 0, plans };
    // Not waited for: what settled() waits on waits for this lookup itself.
    if (settled) settled().then(() => sayBroughtIn(got));
    else sayBroughtIn(got);
    onBroughtIn(changed);
    return { brought: changed.length, plans };
  }

  /** Says which demos got saved marks, `[{ demo, highlights }]`. One left out
   *  since as a copy has no row to find: the message about it says where its
   *  work went. */
  function sayBroughtIn(got) {
    const queued = new Set(getDemos());
    const here = got.filter(({ demo }) => queued.has(demo));
    if (here.length === 0) return;
    const highlights = here.reduce((n, g) => n + g.highlights, 0);
    showToast(STRINGS.REVIEW.libraryBroughtInToast(here.map(({ demo }) => demo.name || fileNameOf(demo.path)), highlights), 'success', 8000);
  }

  return { sync, noteLoaded, flush, lookedUp, isBroughtIn };
}

/** Asks before bringing saved marks into an open project, in turn: the same
 *  scan can ask about identical copies, and a question that was lost would
 *  hold up every later look for copies (lookedUp). */
function askToBringIn(plans, highlights, stillWanted) {
  return confirmInTurn(STRINGS.REVIEW.libraryAskMessage(plans.length, highlights), {
    title: STRINGS.REVIEW.LIBRARY_TITLE,
    confirmLabel: STRINGS.REVIEW.LIBRARY_BRING_IN,
    cancelLabel: STRINGS.REVIEW.LIBRARY_NOT_NOW,
    details: plans.map(({ demo, carried }) => ({
      primary: fileNameOf(demo.path),
      secondary: `${STRINGS.REVIEW.libraryDemoLine(carried.length)} · ${shortFolder(folderOf(demo.path))}`,
      title: demo.path,
    })),
    footer: STRINGS.REVIEW.LIBRARY_ASK_FOOTER,
    focusConfirm: true,
  }, { stillWanted });
}

/** Asks what to do about marks that can't be saved as Studio closes, and
 *  resolves one of UNSAVED_ANSWER; Esc keeps Studio open. It waits only for
 *  another question, not for a window such as Report a problem: that one would
 *  hold up the close with nothing on screen to say why, and this box is drawn
 *  over it. */
async function askAboutUnsaved(count, err, stillWanted) {
  const answer = await confirmInTurn(STRINGS.REVIEW.libraryUnsavedMessage(count), {
    title: STRINGS.REVIEW.LIBRARY_UNSAVED_TITLE,
    details: [{ primary: String(err?.message ?? err) }],
    choices: [
      { id: UNSAVED_ANSWER.TRY_AGAIN, label: STRINGS.REVIEW.LIBRARY_TRY_AGAIN, primary: true },
      { id: UNSAVED_ANSWER.GO_ON, label: STRINGS.REVIEW.LIBRARY_GO_ON_UNSAVED, destructive: true },
    ],
    cancelLabel: STRINGS.REVIEW.LIBRARY_KEEP_OPEN,
  }, { stillWanted, io: { confirm: themedConfirm, dialogOpen: isThemedConfirmOpen, wait: waitMs } });
  if (answer === false) return UNSAVED_ANSWER.KEEP_OPEN;
  // Null: they were saved before it could be asked, which another try finds out.
  return answer ?? UNSAVED_ANSWER.TRY_AGAIN;
}
