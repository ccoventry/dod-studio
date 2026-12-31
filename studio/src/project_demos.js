// project_demos.js
// A project's demos that went missing, moved, changed on disk, or turned up
// as identical copies (#21): the checks, their dialogs and the relocations.
// Moved out of main.js, which owns the queue. The queue array is reassigned
// there, so it's reached through getDemos() rather than held.

import { pickPath } from './pick_path.js';
import { locateMissingDemos, matchDemoFiles, changedDemos, logFrontendEvent } from './ipc_bridge.js';
import { missingDemosLine, changedDemosLine } from './project_log.js';
import { renameDemoInTakeIndex } from './take_index.js';
import { themedConfirm } from './themed_confirm.js';
import { createMergedQuestion } from './themed_confirm_merge.js';
import { showToast } from './toast.js';
import { toastReadMs } from './toast_time.js';
import { STRINGS } from './strings.js';
import { fileNameOf, folderOf, shortFolder, samePath } from './path_display.js';
import { queueProgress } from './queue_progress.js';
import { movedDemoEntry } from './moved_demos_dialog.js';
import { renameDemoJobs } from './queue_demo_jobs.js';
import { knownDemo } from './demo_identity.js';
import { allHighlights, highlightsSetAside } from './set_aside.js';
import { isPicked } from './capture_pick.js';

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, getTakeIndex(), getScanPaths() the pinned folders,
 *   refreshQueue(changed) re-render (and mark the project unsaved when
 *   `changed`), scan(paths, opts) main.js's triggerAutoScan,
 *   removeDemo(demo) take one row out of the queue,
 *   isInUse(demo, options) demo_in_use.js's,
 *   renameDemoPath(oldPath, newPath) master_pane.js's, so a row keeps its tick,
 *   offerOthers({ from, to }, use) missing_demos_look.js's, run after Locate
 *   matched, and onRelocated(moves) queue_match_groups.js's followRelocated,
 *   handed `[{ from, to, file_key, file_tail, cut_off }]` once rows point at their new
 *   files, so their match and half come back (#1973).
 *
 * Every check waits for the disk, and the queue can change meanwhile (a
 * project opened, a row removed or pointed elsewhere). So what a check found
 * is only ever put on the row object it was asked for, while that row is in
 * the queue and still at the path it was asked about.
 */
export function createProjectDemos({
  getDemos, getTakeIndex, getScanPaths, refreshQueue, scan, removeDemo,
  renameDemoPath = () => {}, offerOthers = async () => {}, onRelocated = async () => {},
  isInUse = () => false, progress = queueProgress(),
}) {
  const M = STRINGS.MISSING_DEMOS;
  const toastToRead = (text, type) => showToast(text, type, toastReadMs(text));
  const isQueued = (demo) => getDemos().includes(demo);
  // Those of `demos` that aren't in use (`use`, isInUse's options); a
  // toast names the others.
  const freeOf = (demos, use) => {
    const held = demos.filter((d) => isInUse(d, use));
    if (held.length > 0) toastToRead(STRINGS.MAIN.demosInUse(held.map((d) => d.name || fileNameOf(d.path))), 'error');
    return demos.filter((d) => !held.includes(d));
  };
  // The other row whose own file `path` is: two rows on one file would share
  // its take records and capture one demo's highlights from the other's footage.
  const rowUsing = (path, demo) => getDemos().find((d) => d !== demo && samePath(d.path, path));

  // Where to look for `demos` that moved, nearest first: where each demo was,
  // then the project's folder, then the scan folders. The search is
  // breadth-first in this order, so a demo moved next door is found before a
  // big scan folder uses up the search budget. Scan entries that name single
  // demo files aren't folders to search.
  function searchDirs(demos, projectPath = null, savedScanPaths = []) {
    const parentOf = (p) => p.replace(/[\\/][^\\/]*$/, '');
    const isDemoFile = (p) => /\.dem$/i.test(p);
    return [...new Set([
      ...demos.map((d) => parentOf(d.path)),
      projectPath && parentOf(projectPath),
      ...savedScanPaths.filter((p) => !isDemoFile(p)),
      ...getScanPaths().filter((p) => !isDemoFile(p)),
    ].filter(Boolean))];
  }

  // Which of `demos` aren't at their path, each with the file that is the
  // same demo, if one is: `{ missing: [{ demo, path, candidate, ... }], back }`,
  // `back` those that are where their row says. Null when the check failed.
  // `options` are locateMissingDemos'.
  async function findMissingDemos(demos, dirs, options = {}) {
    const asked = demos.map((demo) => ({ demo, path: demo.path }));
    const answer = await locateMissingDemos(
      asked.map(({ demo, path }) => knownDemo(demo, path)),
      dirs,
      { ...options, taken: getDemos().map((d) => d.path) },
    );
    if (!Array.isArray(answer)) {
      logFrontendEvent(M.SEARCH_FAILED_LOG);
      return null;
    }
    const queued = new Set(getDemos());
    const byPath = new Map(answer.map((m) => [m.path, m]));
    const current = asked.filter(({ demo, path }) => queued.has(demo) && demo.path === path);
    return {
      missing: current.filter(({ path }) => byPath.has(path)).map(({ demo, path }) => ({ ...byPath.get(path), demo, path })),
      back: current.filter(({ path }) => !byPath.has(path)).map(({ demo }) => demo),
    };
  }

  // Gives each row of `missing` (findMissingDemos') the missing state the
  // queue shows (red name, Locate, Use found copy when `candidate` is set).
  // Runtime only: non-enumerable, so no field reaches the project file.
  // Returns the rows marked.
  function markMissing(missing) {
    const queued = new Set(getDemos());
    const runtime = { writable: true, configurable: true, enumerable: false };
    return missing.filter(({ demo, path }) => queued.has(demo) && demo.path === path).map((m) => {
      const set = (name, value) => Object.defineProperty(m.demo, name, { ...runtime, value });
      set('missing', true);
      set('foundAt', m.candidate || null);
      // The search ended on its limit before looking everywhere (#1376).
      set('searchStopped', !m.candidate && m.search_stopped_early === true);
      // A file of its size was left unread: reading it could download it.
      set('onlineOnly', !m.candidate && m.online_only === true);
      // What was found for it ends differently: a damaged copy, most likely.
      set('damagedFound', !m.candidate && m.ends_differ === true);
      return m.demo;
    });
  }

  /** Clears the missing state from those of `demos` that had it: their files
   *  are back. Returns the rows cleared; the caller redraws the queue. */
  function markDemosBack(demos) {
    const back = demos.filter((d) => d.missing);
    back.forEach((d) => {
      d.missing = false;
      d.foundAt = null;
    });
    return back;
  }

  // How many checkMissingDemos calls are under way (project open, Start
  // Capture Batch), for markDemosGone.
  let checksRunning = 0;

  /**
   * Marks `demos`, whose files were there and have gone, as missing, with no
   * dialog: the rows show it (demo_file_recheck.js, a file renamed, moved or
   * deleted while Studio is open). Each is first looked for by its file key
   * near where it was and in the scan folders, so a renamed file gets the
   * row's Use found copy button. A file back by the time the search runs is
   * left as it is. Resolves to the rows marked; the caller redraws the queue.
   * Marks nothing while checkMissingDemos runs, or when one started during
   * the search: that check marks the same rows itself after its dialog, and
   * a second toast with its own Use found copy would contradict the dialog.
   */
  async function markDemosGone(demos) {
    if (demos.length === 0 || checksRunning > 0) return [];
    const found = await findMissingDemos(demos, searchDirs(demos));
    if (!found || checksRunning > 0) return [];
    return markMissing(found.missing);
  }

  /**
   * Looks for missing `demos` again, with no dialog, and puts what it found
   * on their rows: a file back in its place clears the missing state, one
   * found elsewhere gets the row's Use found copy button. Looks where opening
   * the project does: `projectPath` is the open project's file, and
   * `folders` the folders its demos are in. `moved` (`{ from, to }`) is a demo
   * located by hand: the others are looked for where they would be had they
   * moved along with it, first. With `nearMoved` only there and in its new
   * folder, and a row it finds nothing for keeps what an earlier search found.
   * `onSearch` and `onSamePlace` are told how far it is (locateMissingDemos).
   * Resolves `{ found, unfound, back }`, all rows, or null when it failed.
   * The caller redraws the queue.
   */
  async function lookForMoved(demos, {
    projectPath = null, folders = [], moved = null, nearMoved = false, onSearch, onSamePlace,
  } = {}) {
    const dirs = nearMoved ? [folderOf(moved.to)] : searchDirs(demos, projectPath, folders);
    const answer = await findMissingDemos(demos, dirs, { moved, onSearch, onSamePlace });
    if (!answer) return null;
    const { missing } = answer;
    const back = markDemosBack(answer.back);
    const found = markMissing(missing.filter((m) => m.candidate));
    const nothing = missing.filter((m) => !m.candidate);
    if (!nearMoved) markMissing(nothing);
    return { found, unfound: nothing, back };
  }

  // A loaded project's demos may have moved or been deleted since it was
  // saved (#21). Look for each missing one by its file key (size + first
  // 64 KB) and end near the project and its old folders, and ask before using
  // a match. Anything still missing is named in a toast. Also run by Start
  // Capture Batch over the demos with a highlight picked (no project path
  // then). Resolves to how many of `demos` are still missing, null when the
  // check itself failed. `onSearch(missing)` is called when the folder search
  // starts, `onSearched` when it is done, before any dialog (#958). `forStart`:
  // Start Capture Batch asks, which waits for what else could be using one.
  async function checkMissingDemos(...args) {
    checksRunning += 1;
    try {
      return await checkMissingDemosNow(...args);
    } finally {
      checksRunning -= 1;
    }
  }

  async function checkMissingDemosNow(projectPath, savedScanPaths, demos = getDemos(), { onSearch, onSearched, forStart = false } = {}) {
    const answer = await findMissingDemos(demos, searchDirs(demos, projectPath, savedScanPaths), { onSearch });
    onSearched?.();
    if (!answer) return null;
    const { missing } = answer;
    logFrontendEvent(missingDemosLine(demos.length, missing.length, missing.filter((m) => m.candidate).length));
    // A demo marked missing earlier that is back where the queue says.
    const back = markDemosBack(answer.back);
    if (missing.length === 0) {
      if (back.length > 0) refreshQueue(false);
      return 0;
    }

    const found = missing.filter((m) => m.candidate);
    let use = false;
    if (found.length > 0) {
      const details = found.map((m) => movedDemoEntry(m.path, m.candidate));
      use = await themedConfirm(STRINGS.MAIN.RELOCATE_DEMOS_MESSAGE, {
        title: STRINGS.MAIN.RELOCATE_DEMOS_TITLE,
        confirmLabel: STRINGS.MAIN.RELOCATE_CONFIRM,
        cancelLabel: STRINGS.MAIN.RELOCATE_CANCEL,
        details,
        footer: STRINGS.MAIN.RELOCATE_DEMOS_QUESTION,
      });
    }
    // The question can stay open for long, so the files are read again before
    // they are used, and only rows still here and where they were are marked.
    const marked = markMissing(missing);
    if (use) await useFoundCopies(marked.filter((d) => d.foundAt), forStart ? null : {});
    refreshQueue(false);

    const stillMissing = marked.filter((d) => isQueued(d) && d.missing);
    const leftFound = stillMissing.filter((d) => d.foundAt);
    // A file found and gone again was named by useFoundCopies.
    const notFound = missing.filter((m) => !m.candidate && stillMissing.includes(m.demo));
    if (notFound.length > 0) {
      const online = notFound.filter((m) => m.online_only).length;
      const damaged = notFound.filter((m) => m.ends_differ).length;
      toastToRead(STRINGS.MAIN.missingDemosToast(notFound.map((m) => fileNameOf(m.path)), notFound.some((m) => m.search_stopped_early))
        + (online > 0 ? ` ${M.onlineOnlyNote(online)}` : '')
        + (damaged > 0 ? ` ${M.damagedFoundNote(damaged)}` : ''), 'warning');
    }
    if (leftFound.length > 0) {
      showToast(STRINGS.MAIN.leftMissingToast(leftFound.map((d) => fileNameOf(d.path))), 'warning', 15000, {
        action: { label: STRINGS.MAIN.USE_ALL_FOUND_COPIES, onClick: () => useFoundCopies(leftFound) },
      });
    }
    return stillMissing.length;
  }

  // Start Capture Batch's check: a demo can go missing after the queue was
  // loaded. True when every demo with a highlight picked is where the queue
  // says, after any the user chose to relocate; false when one is missing, or
  // null when that couldn't be checked, which a toast here says, or when one
  // has changed, about which the user was asked here.
  // `onProgress({ done, total })` counts the changed-demo check, for Start
  // Capture's line (#953).
  async function pickedDemosPresent({ onProgress = null } = {}) {
    const picked = getDemos().filter((d) => (d.streaks || []).some(isPicked));
    if (picked.length === 0) return true;
    const missing = await checkMissingDemos(null, [], picked, { forStart: true });
    if (missing === null) {
      toastToRead(M.PICKED_CHECK_FAILED, 'error');
      return null;
    }
    if (missing !== 0) return false;

    // A file replaced in place (or pointed at by an older build's "Use it
    // anyway") is at the right path but isn't the demo that was scanned:
    // every highlight would record the wrong moment, and any past its end
    // would leave the game stopped at the end of the demo.
    const changed = await changedDemos(picked.filter((d) => d.file_key).map((d) => knownDemo(d)), onProgress);
    if (changed.length === 0) return true;
    const rescan = await themedConfirm(STRINGS.MAIN.CHANGED_DEMOS_MESSAGE, {
      title: STRINGS.MAIN.CHANGED_DEMOS_TITLE,
      confirmLabel: STRINGS.MAIN.CHANGED_DEMOS_RESCAN,
      cancelLabel: STRINGS.MAIN.RELOCATE_CANCEL_PLAIN,
      details: changed.map((p) => ({ primary: fileNameOf(p), secondary: shortFolder(folderOf(p)), title: p })),
      footer: STRINGS.MAIN.CHANGED_DEMOS_QUESTION,
    });
    logFrontendEvent(changedDemosLine(changed.length, !!rescan));
    if (rescan) await scan(changed);
    return null;
  }

  /**
   * Points each of `demos` at the file found for it (`foundAt`). Each file is
   * read again first (its size, start and end), since it may have moved or
   * changed since; one that isn't the demo any more, or is another row's by
   * now, loses its Use found copy button, and one in use stays where it is
   * (`use`, isInUse's options; null when what uses it asks). Redraws the queue. Resolves
   * `{ used, gone }`, the rows moved and the file names that no longer do, or
   * null when the files couldn't be checked.
   */
  async function relocateFound(demos, use = {}) {
    const pending = demos.filter((d) => d.missing && d.foundAt && isQueued(d))
      .map((demo) => ({ demo, path: demo.path, file: demo.foundAt }));
    if (pending.length === 0) return { used: [], gone: [] };
    const job = progress.begin({ text: M.checkingFound(pending.length) });
    const startedAt = Date.now();
    let answer;
    try {
      answer = await matchDemoFiles(pending.map(({ demo, file }) => knownDemo(demo, file)));
    } finally {
      progress.end(job);
    }
    if (!Array.isArray(answer)) return null;
    const used = [];
    const moves = [];
    const gone = [];
    const stillThere = pending.filter(({ demo, path }) => isQueued(demo) && demo.missing && demo.path === path).map((p) => p.demo);
    const free = new Set(use ? freeOf(stillThere, use) : stillThere);
    pending.forEach(({ demo, file }, i) => {
      if (!free.has(demo)) return;
      if (answer[i] === 'same' && !rowUsing(file, demo)) {
        moves.push(relocateDemo(demo, file));
        used.push(demo);
      } else {
        gone.push(fileNameOf(file));
        demo.foundAt = null;
      }
    });
    logFrontendEvent(M.relocatedLog(used.length, gone.length, Date.now() - startedAt));
    if (used.length + gone.length > 0) refreshQueue(used.length > 0);
    followMoves(moves);
    return { used, gone };
  }

  // Uses the matches a search found for demos left as missing: one row's Use
  // found copy button, or a toast's button for all of them. `use` as in
  // relocateFound.
  async function useFoundCopies(demos, use) {
    const done = await relocateFound(demos, use);
    if (!done) {
      toastToRead(M.FOUND_CHECK_FAILED, 'error');
      return;
    }
    if (done.used.length > 0) showToast(STRINGS.MAIN.relocatedDemosToast(done.used.length), 'success');
    if (done.gone.length > 0) toastToRead(STRINGS.MAIN.foundCopiesGoneToast(done.gone), 'warning');
  }

  // Both questions below are asked once for scans that end close together,
  // as a run of splits' do: a scan's entries join the question already open,
  // and one answer settles every scan waiting on it (#2130).
  const askPickedCopies = createMergedQuestion({
    name: STRINGS.MAIN.PICKED_COPIES_TITLE,
    ask: (groups, replacedAnswer, redraw) => themedConfirm(STRINGS.MAIN.PICKED_COPIES_MESSAGE, {
      title: STRINGS.MAIN.PICKED_COPIES_TITLE,
      confirmLabel: STRINGS.MAIN.PICKED_COPIES_OK,
      hideCancel: true,
      details: groups.map(([kept, names]) => ({
        primary: nameOfRow(kept),
        secondary: STRINGS.MAIN.pickedCopiesSkipped(names),
        title: kept.path,
      })),
      replacedAnswer,
      redraw,
    }),
    merge: mergeKeptGroups,
  });
  const askSwitchToCopies = createMergedQuestion({
    name: STRINGS.MAIN.IDENTICAL_COPIES_TITLE,
    ask: (offered, replacedAnswer, redraw) => themedConfirm(STRINGS.MAIN.IDENTICAL_COPIES_MESSAGE, {
      title: STRINGS.MAIN.IDENTICAL_COPIES_TITLE,
      confirmLabel: STRINGS.MAIN.IDENTICAL_COPIES_SWITCH,
      cancelLabel: STRINGS.MAIN.IDENTICAL_COPIES_KEEP,
      details: offered.map(switchEntry),
      footer: STRINGS.MAIN.IDENTICAL_COPIES_QUESTION,
      replacedAnswer,
      redraw,
    }),
    merge: mergeOffered,
    // A row that left the queue while the question waited (a project opened
    // over it, a row removed) is neither asked about nor relocated.
    keep: (offered) => offered.filter((c) => isQueued(c.sameAs)),
    onAnswer: (ok, offered) => {
      const rows = new Set(ok ? freeOf(offered.map((c) => c.sameAs)) : []);
      if (rows.size === 0) return;
      const moves = offered.filter((c) => rows.has(c.sameAs)).map((c) => relocateDemo(c.sameAs, c.demo.path));
      refreshQueue(true);
      followMoves(moves);
      showToast(STRINGS.MAIN.relocatedDemosToast(moves.length), 'success');
    },
  });

  // Identical copies a scan skipped (#21), in two kinds:
  // - Copies of a demo that was already queued. One the user picked by hand,
  //   or one of a queued demo whose own file is missing, is offered in that
  //   row's place: same file, so the row keeps its highlights, statuses and
  //   notes. Several copies of one row: the shortest name is offered.
  // - Copies of each other within this scan, none queued: the scan kept one
  //   (the shortest name). Picked by hand, they're listed in a dialog; from a folder, a toast.
  async function offerIdenticalCopies(copies, pickedFiles) {
    const byName = (a, b) => fileNameOf(a.demo.path).length - fileNameOf(b.demo.path).length
      || fileNameOf(a.demo.path).localeCompare(fileNameOf(b.demo.path));
    const ofQueued = copies.filter((c) => c.queued);
    const ofEachOther = copies.filter((c) => !c.queued);

    const offered = [];
    const skipped = [];
    [...ofQueued].sort(byName).forEach((c) => {
      const entry = offered.find((o) => o.sameAs === c.sameAs);
      if (entry) {
        // Another copy of the same row: named on that row's entry.
        entry.others.push(fileNameOf(c.demo.path));
      } else if (pickedFiles || c.sameAs.missing) {
        offered.push({ ...c, others: [] });
      } else {
        skipped.push(c);
      }
    });

    if (ofEachOther.length > 0 && pickedFiles) {
      // One entry per demo added, naming the copies that weren't.
      const groups = new Map();
      ofEachOther.forEach((c) => {
        if (!groups.has(c.sameAs)) groups.set(c.sameAs, []);
        groups.get(c.sameAs).push(fileNameOf(c.demo.path));
      });
      await askPickedCopies([...groups]);
    } else {
      skipped.push(...ofEachOther);
    }

    if (skipped.length > 0) {
      showToast(STRINGS.MAIN.identicalCopiesToast(skipped.map((c) => [fileNameOf(c.demo.path), nameOfRow(c.sameAs)])), 'warning', 12000);
    }
    if (offered.length > 0) await askSwitchToCopies(offered);
  }

  // Takes a demo out of the queue and scans `newPath` in its place, with its
  // own highlights: for a file that isn't the one that was scanned (#21).
  async function replaceDemoWithScan(demo, newPath) {
    removeDemo(demo);
    await scan([newPath]);
  }

  // Points a demo, its highlights and the take index at a new file (#21).
  // Returns the move, `{ from, to, file_key, file_tail, cut_off }`, for followMoves.
  function relocateDemo(demo, newPath) {
    const oldPath = demo.path;
    demo.path = newPath;
    // The queue shows the file's name; follow a rename (or a different file).
    if (!demo.name || demo.name === fileNameOf(oldPath)) demo.name = fileNameOf(newPath);
    if (demo.missing) demo.missing = false;
    if (demo.foundAt) demo.foundAt = null;
    allHighlights(demo).forEach((s) => {
      if (s.source_demo === oldPath) s.source_demo = newPath;
      // The cached uid still names the old path; streakUid rebuilds it.
      if ('uid' in s) s.uid = undefined;
    });
    renameDemoInTakeIndex(getTakeIndex(), oldPath, newPath);
    renameDemoPath(oldPath, newPath);
    renameDemoJobs(oldPath, newPath); // a Split or Repair running on it (#2137)
    const { path, ...file } = knownDemo(demo);
    return { from: oldPath, to: path, ...file };
  }

  /**
   * Points rows at the copies Studio made of their files on this PC
   * (local_copies.js, #1993): `copies` is `[{ demo, from, to }]`. Each copy is
   * whole and the same demo, so nothing is read again; a row that left the
   * queue or was pointed elsewhere meanwhile is left as it is, and so is one
   * whose copy another row uses by now. Returns how many rows moved.
   */
  function useLocalCopies(copies) {
    const moves = copies
      .filter(({ demo, from, to }) => isQueued(demo) && demo.path === from && !rowUsing(to, demo))
      .map(({ demo, to }) => relocateDemo(demo, to));
    if (moves.length > 0) refreshQueue(true);
    followMoves(moves);
    return moves.length;
  }

  // Hands the moves on, not waited for: the rows are already at their new
  // files, and the grouping that follows has its own place on the line. A
  // failed follow is logged where it fails (ipc_bridge.js) and the regroup
  // catches its own errors, so the catch only keeps a throw added later from
  // going unhandled.
  function followMoves(moves) {
    if (moves.length === 0) return;
    Promise.resolve(onRelocated(moves)).catch((err) => logFrontendEvent(M.followFailedLog(err)));
  }

  // Whether the file picked for `demo` is the one that was scanned: only that
  // file is read. 'same', 'different', 'different_end' or 'unreadable'.
  async function matchPicked(demo, file) {
    const job = progress.begin({ text: M.CHECKING_PICKED });
    try {
      const answer = await matchDemoFiles([knownDemo(demo, file)]);
      return answer?.[0] ?? 'unreadable';
    } finally {
      progress.end(job);
    }
  }

  // Asks about a pick that isn't the demo that was scanned: the row's
  // highlights are frame numbers in the old file and won't line up, so the
  // only useful thing is to scan it fresh in this row's place.
  async function offerReplacement(demo, newPath, use) {
    const ok = await themedConfirm(STRINGS.MAIN.locateMismatchMessage(demo.name || fileNameOf(demo.path), fileNameOf(newPath)), {
      title: STRINGS.MAIN.LOCATE_MISMATCH_TITLE,
      confirmLabel: STRINGS.MAIN.LOCATE_MISMATCH_CONFIRM,
    });
    if (ok && isQueued(demo) && freeOf([demo], use).length > 0) await replaceDemoWithScan(demo, newPath);
  }

  // Asks about a pick with the demo's size and start but another end: most
  // likely a damaged copy, which no search offers (#1972). Used anyway, the
  // row's highlights line up as far as the copy is whole.
  function askUseOtherEnd(demo, newPath) {
    return themedConfirm(STRINGS.MAIN.locateOtherEndMessage(demo.name || fileNameOf(demo.path), fileNameOf(newPath)), {
      title: STRINGS.MAIN.LOCATE_OTHER_END_TITLE,
      confirmLabel: STRINGS.MAIN.LOCATE_OTHER_END_CONFIRM,
    });
  }

  // Whether the row's own scan is the one in doubt: it read a damaged file,
  // or had no highlight for some of the user's work (set_aside.js). Another
  // file picked for it is then likely the better one.
  function lastScanInDoubt(demo) {
    return !!demo.damage || highlightsSetAside(demo).length > 0;
  }

  // Asks about another file for such a row, points the row at it and scans
  // it there, so the row's work goes to the highlights found in it
  // (rescan_carry.js). The row's saved end stays until then: it is what
  // tells the scan that this is another file.
  async function offerRescanInPlace(demo, newPath, sameStart, use) {
    const from = demo.path;
    const name = demo.name || fileNameOf(from);
    const yes = await themedConfirm(STRINGS.MAIN.locateRescanMessage(name, fileNameOf(newPath), { damaged: !!demo.damage, sameStart }), {
      title: STRINGS.MAIN.locateRescanTitle(sameStart),
      confirmLabel: STRINGS.MAIN.LOCATE_RESCAN_CONFIRM,
    });
    logFrontendEvent(M.locateRescanLog(name, yes));
    if (!yes || !isQueued(demo) || demo.path !== from || refuseUsedPick(demo, newPath, use)) return;
    const move = relocateDemo(demo, newPath);
    refreshQueue(true);
    followMoves([move]);
    await scan([newPath]);
    await offerOthers({ from, to: newPath }, use);
  }

  // Whether `demo` can't be pointed at the file picked for it: the row is in
  // use, or another row uses the file. Refused with a toast.
  function refuseUsedPick(demo, file, use) {
    if (freeOf([demo], use).length === 0) return true;
    const user = rowUsing(file, demo);
    if (user) toastToRead(STRINGS.MAIN.locateAlreadyQueued(user.name || fileNameOf(file)), 'error');
    return Boolean(user);
  }

  // A missing demo's Locate button (#21): pick the file by hand. When the
  // demo has a saved file key and the pick doesn't match it, or ends
  // differently, ask first; when it is used, the other missing demos are
  // looked for near it (#1964).
  // `use`: isInUse's options.
  async function locateDemoByHand(demo, use) {
    if (freeOf([demo], use).length === 0) return;
    const from = demo.path;
    const name = demo.name || fileNameOf(from);
    try {
      const picked = await pickPath({
        field: 'project.locate_demo',
        // Missing, so the dialog starts in its nearest folder that's left.
        current: from,
        multiple: false,
        title: STRINGS.MAIN.LOCATE_DEMO_DIALOG_TITLE,
        filters: [{ name: 'Demo', extensions: ['dem'] }],
      });
      const newPath = Array.isArray(picked) ? picked[0] : picked;
      if (!newPath || !isQueued(demo)) return;
      if (refuseUsedPick(demo, newPath, use)) return;
      let otherEnd = false;
      if (demo.file_key) {
        const match = await matchPicked(demo, newPath);
        logFrontendEvent(M.locateLog(name, match));
        if (!isQueued(demo) || demo.path !== from) return;
        if (match === 'unreadable') {
          toastToRead(M.pickUnreadable(fileNameOf(newPath)), 'error');
          return;
        }
        if (match !== 'same' && lastScanInDoubt(demo)) {
          await offerRescanInPlace(demo, newPath, match === 'different_end', use);
          return;
        }
        if (match === 'different') {
          await offerReplacement(demo, newPath, use);
          return;
        }
        otherEnd = match === 'different_end';
        if (otherEnd) {
          const yes = await askUseOtherEnd(demo, newPath);
          logFrontendEvent(M.locateOtherEndLog(name, yes));
          if (!yes || !isQueued(demo) || demo.path !== from) return;
        }
        // A scan can have added the file as a row of its own meanwhile.
        if (refuseUsedPick(demo, newPath, use)) return;
      }
      const move = relocateDemo(demo, newPath);
      // The user's word stands from here on: with its old end saved, Start
      // Capture Batch would call the file changed every time.
      if (otherEnd) ['file_tail', 'file_full'].forEach((key) => delete demo[key]);
      refreshQueue(true);
      followMoves([move]);
      showToast(STRINGS.MAIN.relocatedDemosToast(1), 'success');
      // A demo from before keys were saved was taken on the user's word, so
      // it says nothing about where the others are.
      if (demo.file_key) await offerOthers({ from, to: newPath }, use);
    } catch (err) {
      console.error('Locate demo error:', err);
    }
  }

  return {
    checkMissingDemos,
    pickedDemosPresent,
    markDemosGone,
    markDemosBack,
    lookForMoved,
    relocateFound,
    useFoundCopies,
    useLocalCopies,
    offerIdenticalCopies,
    locateDemoByHand,
  };
}

/** A queued row's name as the copies questions show it. */
function nameOfRow(demo) {
  return demo.name || fileNameOf(demo.path);
}

/** The copies question's line for one copy offered in a queued row's place. */
function switchEntry(c) {
  return {
    primary: STRINGS.MAIN.relocateRenamed(nameOfRow(c.sameAs), fileNameOf(c.demo.path)),
    // The queued file hasn't moved, so not "now in": either the same
    // folder as it, or where the copy is.
    secondary: (c.sameAs.missing
      ? STRINGS.MAIN.identicalCopyQueuedMissing(shortFolder(folderOf(c.demo.path)))
      : samePath(folderOf(c.demo.path), folderOf(c.sameAs.path))
        ? STRINGS.MAIN.IDENTICAL_COPY_SAME_FOLDER
        : STRINGS.MAIN.identicalCopyFolder(shortFolder(folderOf(c.demo.path))))
      + (c.others.length ? STRINGS.MAIN.identicalCopyOthers(c.others) : ''),
    title: c.demo.path,
  };
}

/** The copies offered so far with `more` added (#2130): a copy of a row
 *  already offered is named on that row's entry, as within one scan. */
export function mergeOffered(offered, more) {
  const merged = offered.map((c) => ({ ...c, others: [...c.others] }));
  for (const c of more) {
    const entry = merged.find((o) => o.sameAs === c.sameAs);
    if (entry) entry.others.push(fileNameOf(c.demo.path), ...c.others);
    else merged.push(c);
  }
  return merged;
}

/** The `[kept, names]` lists of copies left out with `more` added (#2130):
 *  one entry per kept demo. */
export function mergeKeptGroups(groups, more) {
  const merged = groups.map(([kept, names]) => [kept, [...names]]);
  for (const [kept, names] of more) {
    const entry = merged.find(([k]) => k === kept);
    if (entry) entry[1].push(...names);
    else merged.push([kept, [...names]]);
  }
  return merged;
}
