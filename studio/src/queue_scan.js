// queue_scan.js
// Scanning demos into the Master Demo Queue: + Add Demo Files, + Add Folder,
// Cancel Scan, the scan_progress status line, and triggerAutoScan, which
// merges a scan's results into the queue. Moved out of main.js (#683), which
// owns the queue, the selection and the pinned-folder list; they're reached
// through the getters and setters below.

import { pickPath } from './pick_path.js';
import { listen } from '@tauri-apps/api/event';
import { scanDirectory, cancelScan, logFrontendEvent } from './ipc_bridge.js';
import { renderMasterList } from './master_pane.js';
import { refreshMapWarnings } from './map_warnings.js';
import { refreshTeamsPane } from './teams_pane.js';
import { renameUidsInTakeIndex } from './take_index.js';
import { scanIsCurrent } from './scan_version.js';
import { fillFileTails, keepWhatItHeld, noteWhatTheyHold, queuedDemos } from './demo_identity.js';
import { applyRescanWork, matchRescanHighlights, rescanReport } from './rescan_carry.js';
import { keepSetAside } from './set_aside.js';
import { shownDemos, updateStreakVisuals } from './detail_pane.js';
import { splitIdenticalCopies, splitKeptOriginals, withoutRemoved, rowsByPath, keepRowsPath } from './demo_copies.js';
import { fileNameOf, namesApart, samePath } from './path_display.js';
import { SCAN_HOLDS_PROJECT_LINE } from './project_log.js';
import { parseClock, timeLeftText, scanEndLogLine, scanFailedLogLine } from './scan_progress.js';
import { learnFromScan } from './rescan_estimate.js';
import { forgetRepairTry } from './repair_status.js';
import { readLastRun, rememberLastRun } from './progress_view.js';
import { durationTextMs } from './time_format.js';
import { SCAN_STEPS, nest, placed, queueProgress, scanFoldersKey, scanStepView } from './queue_progress.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

// The scan reads the demos the analyzer cache has first (#687); its time
// left is measured from when the parses after them started.
const scanParses = parseClock();

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue (merged into in place), setSelectedDemoIdx(idx),
 *   getSelectedDemoIdx() (what a failed scan puts back on screen),
 *   selectDemoAndRenderDetail(demo, idx), updateDemoFooter(demos),
 *   markProjectDirty(), readScanWorkers(), offerIdenticalCopies(copies,
 *   pickedFiles) from project_demos.js, rememberRecentFolder(folder) puts a
 *   scanned folder at the top of Recent and saves it (#533),
 *   persistAppSettings(), and regroupMatches({ within })
 *   from queue_match_groups.js, run after a scan so {match} and {half}
 *   know the new demos (#685), as the last step on the scan's bar (#951),
 *   and getTakeIndex() the project's take index,
 *   whose uids follow a rescanned highlight's work (rescan_carry.js), and
 *   settleCopies(added, options) queue_covered_demos.js's settleAdded, and
 *   noteSaved() project_session.js's, for a scan that changed nothing (#1963),
 *   and noteOwnChange() its, for the ends a scan filled in (#1972).
 *   Scans run one at a time, so regroupMatches and settleCopies, which run
 *   inside a scan's turn, must never start a scan and wait for it.
 */
export function createQueueScan({
  getDemos,
  setSelectedDemoIdx,
  getSelectedDemoIdx = () => null,
  selectDemoAndRenderDetail,
  updateDemoFooter,
  markProjectDirty,
  readScanWorkers,
  offerIdenticalCopies,
  rememberRecentFolder = async () => {},
  persistAppSettings,
  regroupMatches = () => {},
  getTakeIndex = () => ({}),
  settleCopies = async () => ({ leftOut: [], replaced: [] }),
  noteSaved = () => () => {},
  noteOwnChange = () => {},
}) {
  // ── scan_progress event listener (registered once on load) ────────────────
  // Cancel was clicked and the scan hasn't said it stopped yet: the status
  // line says so instead of a toast, so it isn't followed a moment later by
  // the cancelled one (#843).
  let cancelling = false;
  // The running scan: where it draws on the queue's line (queue_progress.js),
  // how many folders the last scan of the same paths listed, and the most
  // this one has listed so far.
  let active = null;
  // Each scan's id, passed to the backend and carried back on its events.
  // It starts from the clock so a reload of the page mid-scan cannot hand the
  // next scan the id of one the backend is still running.
  let scanSeq = Date.now();
  const progress = queueProgress();
  listen('scan_progress', (event) => {
    const p = event.payload || {};
    const cancelScanBtn = document.querySelector('#cancel-scan-btn');

    // Demos the scan could not read (#23). Only the final event carries it.
    // The backend logs each one with its reason as it skips it, and the toast
    // is logged too (#2252).
    const skipped = Array.isArray(p.skipped) ? p.skipped : [];
    if (skipped.length > 0) {
      showToast(STRINGS.MAIN.skippedDemosToast(skipped), 'warning', 10000);
    }

    // Scans run one after another, and a scan's last event can land after
    // the next one has started: only the running scan's events count (#1737).
    if (!active || p.scan_id !== active.id) return;
    if (p.cancelled || p.status === 'Complete') {
      // The scan's end line says how it went, once its demos are merged.
      cancelling = false;
      if (cancelScanBtn) cancelScanBtn.disabled = true;
      return;
    }
    if (p.listing) active.foldersSeen = Math.max(active.foldersSeen, p.folders ?? 0);
    // While folders are being listed (#843) or their demos' keys read, no
    // parse has started, so the parse clock must not start either.
    const timeLeft = p.listing || p.keying ? '' : timeLeftText(p, scanParses.elapsed(p.scanned, p.cached));
    const view = scanStepView(p, { expectedFolders: active.expectedFolders, timeLeft });
    if (!view) return;
    const shown = placed(nest(active.place, SCAN_STEPS[view.step]), view);
    if (cancelling) {
      progress.show(active.place.job, { ...shown, text: STRINGS.MAIN.SCAN_CANCELLING_STATUS });
    } else {
      progress.show(active.place.job, shown);
      if (cancelScanBtn) cancelScanBtn.disabled = false;
    }
  });

  // ── Cancel Scan button ────────────────────────────────────────────────────
  const cancelScanBtn = document.querySelector('#cancel-scan-btn');
  if (cancelScanBtn) {
    cancelScanBtn.disabled = true;
    cancelScanBtn.addEventListener('click', async () => {
      cancelScanBtn.disabled = true;
      cancelling = true;
      if (active) progress.show(active.place.job, { text: STRINGS.MAIN.SCAN_CANCELLING_STATUS });
      try {
        if (active) await cancelScan(active.id);
      } catch (_) {
        /* already toasted in ipc_bridge */
        cancelling = false;
      }
    });
  }

  // "Include subfolders" (#531), saved with the settings when changed.
  const subfoldersBox = document.querySelector('#scan-include-subfolders');
  const includeSubfolders = () => subfoldersBox?.checked ?? true;
  const gamePath = () => document.querySelector('#hl-path-input')?.value?.trim() || undefined;
  subfoldersBox?.addEventListener('change', () => persistAppSettings());

  // Scans running or waiting their turn: the buttons are disabled, and a
  // drop waits (#530). Scans run one at a time (`triggerAutoScan`).
  let scansInFlight = 0;
  // Those whose demos aren't in the queue yet: they go into whichever project
  // is open when they come, so the project they were added to stays open.
  let scansToMerge = 0;
  let scanChain = Promise.resolve();

  // Draws the queue as it stands: after a failed scan, in place of the
  // scanning row.
  function restoreQueueTable() {
    try {
      renderMasterList(getDemos(), getSelectedDemoIdx(), selectDemoAndRenderDetail);
    } catch (err) {
      console.error('Could not redraw the queue after a failed scan:', err);
      logFrontendEvent(STRINGS.MAIN.scanRedrawFailedLog(err));
    }
  }

  // Scans only the given paths and merges the results into the existing
  // master list (replacing entries with matching `path`, appending new ones).
  // `scanPaths` is the app-wide pinned-folder list (settings' pinned_folders,
  // also the Demo Analyzer's Pinned tier) -- it must NOT be re-walked on every
  // add, or every scan re-processes every folder ever added across the app's
  // lifetime. Capture's output folders are a separate list (targetDrives).
  //
  // Resolves true when the scan ran (a cancelled one included), false when it
  // failed -- e.g. every picked path is gone, which the backend reports (#432).
  // `pickedFiles`: the paths are files the user picked one by one (+ Add
  // Demo Files), so a copy of a queued demo is offered in its place rather
  // than only skipped (#21).
  // `leaveOutCopies`: the user is adding these, so a demo whose highlights
  // are all in another copy in the project gets no row, and one it covers is
  // replaced (#1963). Off for a scan that needs the rows it asked for (a
  // split's pieces, a repaired demo, a rescan, the game's own review).
  // `settle(added, options)`: what is done with the demos it adds in place of
  // that, with settleCopies' arguments, and in its options whether the scan was
  // `cancelled`, and its answer. It is called with no demos when none could be read;
  // the caller says how it went. `besides`: a queued demo the path scanned is another
  // copy of, which it is never skipped for (#1584). `staysOpen`: the open demo stays the
  // open one, not the first scanned.
  // `within`: the scan is a step of a bigger job on the queue's line (a
  // split's, queue_split.js), as a queue_progress.js place; it draws there
  // and leaves the job's end to its owner. Otherwise it is its own job.
  //
  // Scans run one after another: several Split Maps at once each add their
  // pieces with a scan, and the progress events, the Cancel button and the
  // backend's cancel flag all belong to one scan at a time. Cancel Scan stops
  // the running scan only; the ones waiting still run (a split's pieces
  // must still come in; its row waits in the queue for them, queue_swap.js).
  // Nothing a scan awaits in its turn may itself wait for a scan
  // (regroupMatches), or the line never moves on.
  function triggerAutoScan(pathsToScan, options = {}) {
    return scanFor(pathsToScan, options).then((r) => r.ok);
  }

  // triggerAutoScan's whole result: `ok`, `cancelled` when Cancel stopped
  // it, `addedNothingCancelled`, set when Cancel stopped it before it
  // added anything (e.g. while it was still listing a whole drive's
  // folders, #843), `copies`, the files it left out as identical copies of a
  // row in the queue (`{ demo, sameAs }`, #21), `copiesGone`, those whose row
  // left the queue while it ran or whose other file couldn't be read, and `added` (runScan).
  function scanFor(pathsToScan, options = {}) {
    if (!pathsToScan || pathsToScan.length === 0) return Promise.resolve({ ok: false, cancelled: false, addedNothingCancelled: false, added: [] });
    const within = options?.within ?? null;
    if (scansInFlight > 0 && within) {
      progress.show(within.job, placed(nest(within, SCAN_STEPS.looking), {
        text: STRINGS.MAIN.SCAN_WAITING, pct: 0, indeterminate: true,
      }));
    }
    scansInFlight += 1;
    scansToMerge += 1;
    let waiting = true;
    const onMerged = () => {
      if (waiting) scansToMerge -= 1;
      waiting = false;
    };
    const run = scanChain.then(() => runScan(pathsToScan, { ...options, onMerged })).finally(onMerged);
    scanChain = run.catch(() => {}); // keeps the chain alive; the caller of the run handles its error
    // The copies question waits for the user, so it comes after this
    // scan's turn, not inside it: the next scan need not wait for an answer.
    return run
      .then(async (r) => {
        if (r.copies.length > 0) await askAboutCopies(r);
        return r;
      })
      .finally(() => { scansInFlight -= 1; });
  }

  // The scan has ended and its demos are in: a question that fails is said and logged,
  // never the scan's own error.
  async function askAboutCopies({ copies, pickedFiles }) {
    try {
      await offerIdenticalCopies(copies, pickedFiles);
    } catch (err) {
      logFrontendEvent(STRINGS.MAIN.identicalCopiesFailedLog(copies.length, err));
      showToast(STRINGS.MAIN.identicalCopiesFailedToast(copies.length), 'warning', 12000);
    }
  }

  // `onScanId(id)` tells the caller which scan it is waiting for, so it can
  // tell that scan's progress events from any other's. `added` in the
  // result is the paths of the demos this scan put in as new rows (not the
  // ones it rescanned), and `onAdded(added)` hears them as soon as they are
  // in, so a caller whose wait rejects later still knows them (queue_swap.js).
  // `onMerged()` is told once its demos are in and the copies settled: another
  // project can be opened from then on (refuseDuringScan).
  // `beforeGrouping(demos, { cancelled, copies })` is handed the demos the scan put
  // in the queue, in the scan's turn before the match grouping runs: a demo
  // that stands in for another (a repair's, #2081) takes its place in its
  // demo group before demo groups asks about the sets the grouping finds.
  // `cancelled` says Cancel Scan stopped it, when queue_swap.js keeps the
  // original's row and its place, and `copies` are the result's: a queued one
  // can be what stands in (#2444). It must not wait for a scan. The swap
  // passes that original's row, still queued, as `besides`: no new demo
  // counts as an identical copy of it. A repaired connection stall (#2297) changes a few bytes
  // partway, so the repaired demo has the original's size, start and end,
  // and would be left out as its copy (#21).
  async function runScan(pathsToScan, {
    pickedFiles = false, leaveOutCopies = false, settle = null, besides = null, staysOpen = false, within = null, onScanId = null, onAdded = null,
    beforeGrouping = null, onMerged = () => {},
  } = {}) {
    const addedDemos = [];
    const addedPaths = () => addedDemos.map((d) => d.path);
    const failed = { ok: false, cancelled: false, addedNothingCancelled: false, copies: [], pickedFiles, added: [] };
    cancelling = false;

    const addFilesBtn = document.querySelector('#add-files-btn');
    const addFolderBtn = document.querySelector('#add-folder-btn');
    const cancelScanBtnInner = document.querySelector('#cancel-scan-btn');

    if (addFilesBtn) addFilesBtn.disabled = true;
    if (addFolderBtn) addFolderBtn.disabled = true;
    if (cancelScanBtnInner) cancelScanBtnInner.disabled = false;
    // On the line the moment it starts, before the backend says anything:
    // a whole drive takes a while to list (#951).
    const job = within ? null : progress.begin();
    const place = within ?? { job, range: [0, 100] };
    progress.show(place.job, placed(nest(place, SCAN_STEPS.looking), {
      text: STRINGS.MAIN.SCAN_STARTING, pct: 0, indeterminate: true,
    }));
    const foldersKey = scanFoldersKey(pathsToScan, includeSubfolders());
    // This scan's own record, where its end reads its counts; `active` is
    // the same record while it runs, for the progress events.
    const mine = { id: ++scanSeq, place, expectedFolders: readLastRun(foldersKey), foldersSeen: 0 };
    active = mine;
    onScanId?.(mine.id);
    // The line the scan ends on; `finally` puts it up if the scan didn't.
    let endLine = null;
    scanParses.reset();
    const startedAt = Date.now();
    logFrontendEvent(STRINGS.SCAN_PROGRESS.startLog(pathsToScan.length));

    const masterTableBody = document.querySelector('#master-demo-table-body');
    if (masterTableBody) masterTableBody.innerHTML = `<tr style="text-align:center"><td colspan="7">${STRINGS.MAIN.SCANNING_PLEASE_WAIT_ROW}</td></tr>`;

    try {
      // Demos already queued and unchanged on disk are skipped, not
      // re-parsed; ones an older Studio scanned (older highlight detection,
      // or a field a scan now fills missing: scan_version.js) are scanned,
      // past the analyzer cache when their file is another one now. One with
      // no key goes too, so its file is never taken for a new one's copy.
      const beside = () => getDemos().filter((d) => !(besides && samePath(d.path, besides.path)));
      const known = queuedDemos(beside(), scanIsCurrent);
      const outcome = await scanDirectory(mine.id, pathsToScan, known, readScanWorkers(), { includeSubfolders: includeSubfolders(), gamePath: gamePath() });
      const { unchanged, copies: unparsedCopies = [], cancelled = false } = outcome;
      // A swap's scan (`besides`) asked for its pieces itself, whatever their rows did.
      const scanned = besides ? outcome.demos : withoutRemoved(outcome.demos, known, getDemos());
      const addedNothingCancelled = cancelled && scanned.length === 0;
      const endsFilled = fillFileTails(getDemos(), outcome.file_tails, known);
      if (endsFilled > 0) {
        logFrontendEvent(STRINGS.SCAN_PROGRESS.endsFilledLog(endsFilled));
        noteOwnChange();
      }
      noteWhatTheyHold([...getDemos(), ...scanned], outcome.differing);
      // An identical copy under another name would be a second row for the
      // same demo, capturing every highlight twice (#21). The scan skips them
      // before parsing (`unparsedCopies`, each naming the queued or scanned
      // demo it copies); the split below is a fallback for any that reach
      // here parsed.
      const { keep: newlyScanned, copies } = splitIdenticalCopies(beside(), scanned);
      // A protocol-47 original kept beside its converted demo (#1553) is
      // not the same file, so it is never offered in that row's place, and
      // picked on its own it would add nothing without a word: say why.
      const { kept: keptOriginals, rest: identical } = splitKeptOriginals(unparsedCopies);
      const copiesGone = [];
      identical.forEach((c) => {
        // `queued`: a row whose file is unchanged. A changed one counts only by
        // its new scan, which a cancel or a failed read leaves out.
        // One left out itself, as a row's copy, stands for that row.
        const sameAs = (c.queued ? getDemos() : newlyScanned).find((d) => samePath(d.path, c.same_as))
          ?? copies.find((other) => samePath(other.demo.path, c.same_as))?.sameAs;
        const demo = { path: c.path, name: fileNameOf(c.path) };
        if (sameAs) copies.push({ demo, sameAs });
        else copiesGone.push({ demo, sameAs: { path: c.same_as, name: fileNameOf(c.same_as) } }); // `sameAs` couldn't be read, or its row is gone
      });
      copies.forEach((c) => { c.queued = getDemos().some((d) => samePath(d.path, c.sameAs.path)); });

      // Merge: replace any existing demo with the same path (Windows paths: any case, either slash), append new ones.
      // (Prior behavior replaced the whole master list with the result of
      // re-scanning everything in `scanPaths`, which is what caused a single
      // "Add Demo Files" click to report hundreds of demos.)
      const rows = rowsByPath(getDemos());
      const rescans = [];
      newlyScanned.forEach((demo) => {
        // Added back, or changed on disk: what a repair of it came to may
        // not hold for the file now (its repair deleted, a fresh copy over
        // it), so Highlight Details offers Repair again (#1974).
        forgetRepairTry(demo.path);
        const existingIdx = rows.of(demo.path);
        if (existingIdx !== undefined) {
          // A re-scan produces brand new streak objects, so replacing
          // outright would wipe every status, mark, note and Kill Range
          // edit on this demo: carry that work across (rescan_carry.js), and
          // keep with the demo what this scan doesn't have.
          const previous = getDemos()[existingIdx];
          keepRowsPath(demo, previous.path);
          const result = matchRescanHighlights(previous, demo);
          keepWhatItHeld(demo, previous);
          renameUidsInTakeIndex(getTakeIndex(), applyRescanWork(previous, result));
          // The scan worked out the ticks, kill count and texts for every kill; the Kill
          // Range just carried over may be narrower.
          [...result.carried, ...result.joined].forEach((c) => updateStreakVisuals(c.to));
          keepSetAside(demo, result.setAside);
          rescans.push({ previous, result });
          getDemos()[existingIdx] = demo;
        } else {
          rows.add(demo.path, getDemos().length);
          getDemos().push(demo);
          addedDemos.push(demo);
        }
      });
      if (addedDemos.length > 0) onAdded?.(addedPaths());
      logFrontendEvent(scanEndLogLine({
        cancelled,
        ms: Date.now() - startedAt,
        read: scanned.length,
        unchanged,
        outcome,
      }));
      // This PC's full-read rate, for the rescan prompt's estimate (#937).
      const rateLog = learnFromScan(outcome);
      if (rateLog) {
        logFrontendEvent(rateLog);
        persistAppSettings();
      }
      const carryReport = rescanReport(rescans);
      carryReport.log.forEach((line) => logFrontendEvent(line));

      // footer is also updated on the Complete scan_progress event, but set
      // it here in case the event arrives before renderMasterList finishes.
      updateDemoFooter(getDemos());
      // Noted before the scan's own mark, which goes again when every demo it
      // added turns out to be a copy; a demo scanned again is a change.
      const takeBack = rescans.length === 0 ? noteSaved() : () => {};
      if (newlyScanned.length > 0) markProjectDirty();
      // Before the copies are settled, which can move on the work this says
      // stays with its demo, and says so after it.
      if (carryReport.toast) showToast(carryReport.toast.text, carryReport.toast.type, 10000);
      // After markProjectDirty, which has the review library look up the new
      // demos' saved marks: those move with the rest of a demo's work.
      const openBefore = getDemos()[getSelectedDemoIdx()];
      // Its highlights, or its demo group's, are new ones now: what is typed or picked while
      // the copies are settled, which reads files, would go onto the old ones and be lost.
      if (rescans.some(({ previous }) => shownDemos().includes(previous))) selectDemoAndRenderDetail(openBefore, getSelectedDemoIdx());
      const settler = settle ?? (leaveOutCopies ? settleCopies : null);
      const { leftOut, replaced } = settle || (settler && addedDemos.length > 0)
        ? await leaveCopiesOut((added, options) => settler(added, { ...options, cancelled, copies }), addedDemos, place, (marks) => takeBack(marks + 1))
        : { leftOut: [], replaced: [] };
      if (!settle) {
        showToast(...(cancelled
          ? [STRINGS.MAIN.scanCancelledToast(newlyScanned.length - leftOut.length), 'info']
          : [STRINGS.MAIN.scanCompleteToast(newlyScanned.length, unchanged), 'success']));
      }
      // The backend wrote the activity log's line (#531).
      if (outcome.cap?.depth || outcome.cap?.entries) showToast(STRINGS.MAIN.scanCapToast(outcome.cap), 'warning', 12000);
      // The first demo scanned, or the copy that stands in for it.
      const firstScanned = leftOut.find((p) => p.demo === newlyScanned[0])?.keepers[0] ?? newlyScanned[0];
      const fallbackIdx = getDemos().length > 0 ? 0 : null;
      // A caller's settler can have taken out what was scanned, or got nothing: what was
      // open stays.
      // As it is now, for one that the user opened while the copies were settled.
      const openNow = getDemos()[getSelectedDemoIdx()];
      const standsIn = replaced.find((plan) => plan.demo === openBefore)?.keepers[0];
      const toOpen = staysOpen ? [standsIn, openNow, firstScanned] : [firstScanned, settle && openBefore];
      const selectedDemoIdx = toOpen
        .map((demo) => getDemos().indexOf(demo)).find((idx) => idx >= 0) ?? fallbackIdx;
      setSelectedDemoIdx(selectedDemoIdx);
      // renderMasterList calls this with (null, null) whenever the queue is
      // empty (e.g. after Clear All) — selectDemoAndRenderDetail resets the
      // telemetry UI instead of dereferencing a demo that isn't there.
      renderMasterList(getDemos(), selectedDemoIdx, selectDemoAndRenderDetail);
      if (selectedDemoIdx !== null) {
        selectDemoAndRenderDetail(getDemos()[selectedDemoIdx], selectedDemoIdx);
      }
      // Reads 64 KB per demo and one map file per distinct map, so it runs
      // after the scan rather than inside it. Not awaited: the queue is already
      // usable, and a demo whose map is missing is still worth listing.
      refreshMapWarnings(
        newlyScanned.filter((d) => getDemos().includes(d)).map((d) => d.path),
        document.querySelector('#hl-path-input')?.value?.trim() || ''
      );
      refreshTeamsPane();
      onMerged();
      // Which match and half each demo is (#685), from the analyzer cache
      // the scan just warmed: the scan's last step, on its bar (#951). It
      // takes a moment, more when the queue is grouped by match and some
      // queued demos aren't cached yet.
      if (newlyScanned.length > 0) {
        beforeGrouping?.(newlyScanned.filter((d) => getDemos().includes(d)), { cancelled, copies });
        await regroupMatches({ within: nest(place, SCAN_STEPS.grouping) });
      }
      if (!cancelled) rememberLastRun(foldersKey, mine.foldersSeen);
      const seconds = durationTextMs(Date.now() - startedAt);
      const added = addedDemos.length - leftOut.length;
      endLine = (cancelled
        ? STRINGS.MAIN.scanCancelledLine(seconds, newlyScanned.length - leftOut.length)
        : STRINGS.MAIN.scanDoneLine(seconds, {
          added, rescanned: rescans.length, unchanged, leftOut: leftOut.length, replaced: replaced.length,
        }))
        + STRINGS.MAIN.skippedStatusSuffix(Number(outcome.skipped) || 0);
      progress.end(job, endLine);
      if (keptOriginals.length > 0) {
        showToast(STRINGS.MAIN.keptOriginalsToast(keptOriginals.map((c) => ({
          name: fileNameOf(c.path), partner: fileNameOf(c.same_as), queued: Boolean(c.queued),
        }))), 'info', 12000);
      }
      // A swap (`besides`) says itself which of its files stay out (queue_swap.js, copy_switch.js).
      if (!besides && !cancelled && copiesGone.length > 0) showToast(STRINGS.MAIN.copiesGoneToast(copiesGone.map(copyNames)), 'warning', 12000);
      const { offered, orphaned } = splitByQueuedOriginal(copies);
      if (orphaned.length > 0) logFrontendEvent(STRINGS.COVERED_DEMOS.identicalLeftOutLog(orphaned.length, fileNameOf(orphaned[0].demo.path), fileNameOf(orphaned[0].sameAs.path)));
      return { ok: true, cancelled, addedNothingCancelled, copies: offered, copiesGone: [...copiesGone, ...orphaned], pickedFiles, added: addedPaths() };
    } catch (err) {
      console.error("Error scanning directories:", err);
      logFrontendEvent(scanFailedLogLine(Date.now() - startedAt, err));
      showToast(STRINGS.MAIN.scanErrorToast(err), 'error');
      endLine = STRINGS.MAIN.scanErrorStatus(err);
      // The "Scanning... please wait." row went up before the scan; nothing
      // else replaces it when the scan fails, so the queue is drawn again as
      // it was (or its empty state).
      restoreQueueTable();
      return { ...failed, added: addedPaths() };
    } finally {
      if (addFilesBtn) addFilesBtn.disabled = false;
      if (addFolderBtn) addFolderBtn.disabled = false;
      if (cancelScanBtnInner) cancelScanBtnInner.disabled = true;
      if (active === mine) active = null;
      progress.end(job, endLine);
    }
  }

  // A left-out file and the one it was taken for a copy of, by names that tell them apart.
  function copyNames({ demo, sameAs }) {
    const [name, other] = namesApart([demo.path, sameAs.path]);
    return { name, other };
  }

  // The scan's demos are in the queue whatever happens here: a failure
  // leaves the copies as rows and is logged, never the scan's own error.
  async function leaveCopiesOut(settle, addedDemos, place, takeBackMarks) {
    progress.show(place.job, placed(nest(place, SCAN_STEPS.grouping), {
      text: STRINGS.COVERED_DEMOS.LOOKING, pct: 0, indeterminate: false,
    }));
    try {
      return await settle(addedDemos, { takeBackMarks });
    } catch (err) {
      logFrontendEvent(STRINGS.COVERED_DEMOS.failedLog(err));
      return { leftOut: [], replaced: [] };
    }
  }

  // The identical copies whose demo still has a row (`offered`), and those
  // whose demo was just left out or replaced (`orphaned`, #1963), which have
  // no row to be offered in the place of.
  function splitByQueuedOriginal(copies) {
    const queued = new Set(getDemos().map((d) => d.path));
    return {
      offered: copies.filter((c) => queued.has(c.sameAs.path)),
      orphaned: copies.filter((c) => !queued.has(c.sameAs.path)),
    };
  }

  // Native Demo Files Ingestion (+ Add Demo Files)
  const addFilesBtn = document.querySelector('#add-files-btn');
  if (addFilesBtn) {
    addFilesBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'queue.add_files',
          multiple: true,
          filters: [{ name: STRINGS.MAIN.DEMO_FILES_FILTER_NAME, extensions: ['dem'] }],
          title: STRINGS.MAIN.SELECT_DEMO_FILES_TITLE
        });
        if (selected) {
          const files = Array.isArray(selected) ? selected : [selected];
          // Files aren't remembered in the pinned-folder list (only folders
          // are); the scan itself adds them to the queue and the project.
          await triggerAutoScan(files, { pickedFiles: true, leaveOutCopies: true });
        }
      } catch (err) {
        console.error("Error opening demo files dialog:", err);
      }
    });
  }

  // Shared by + Add Folder and the Setup window's demo step (#599).
  async function addDemoFolder(folder) {
    // Always scan (#432): a folder added before, then emptied from the
    // list (bin icon, Clear All), used to be a silent no-op here. The merge
    // in triggerAutoScan replaces demos by path, so a re-scan adds no
    // duplicate rows. The folder goes into Recent, not the pinned list
    // (#533): pinning is the user's own choice. A folder that turned out
    // not to exist, or a scan cancelled before it added anything (a drive
    // root the user gave up on), is not remembered.
    const { ok, addedNothingCancelled } = await scanFor([folder], { leaveOutCopies: true });
    if (ok && !addedNothingCancelled) await rememberRecentFolder(folder);
  }

  // Native Demo Folder Ingestion (+ Add Folder)
  const addFolderBtn = document.querySelector('#add-folder-btn');
  if (addFolderBtn) {
    addFolderBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'queue.add_folder',
          directory: true,
          multiple: false,
          title: STRINGS.MAIN.SELECT_DEMO_FOLDER_TITLE
        });
        if (selected) await addDemoFolder(Array.isArray(selected) ? selected[0] : selected);
      } catch (err) {
        console.error("Error opening demo directory dialog:", err);
      }
    });
  }

  // Demos and folders dropped from Windows (#530): one scan, as + Add Demo
  // Files and + Add Folder would. Dropped files count as picked by hand, so
  // a copy of a queued demo is offered in its place (#477); the folders go
  // into Recent like + Add Folder's.
  async function addDroppedPaths(files, folders) {
    const { ok, addedNothingCancelled } = await scanFor([...files, ...folders], { pickedFiles: files.length > 0, leaveOutCopies: true });
    if (!ok || addedNothingCancelled) return;
    // Last to first, so the first folder dropped ends up on top of Recent.
    for (const folder of [...folders].reverse()) await rememberRecentFolder(folder);
  }

  /** While a scan's demos are still to come in, refuses to put another project
   *  in this one's place, with a toast, and returns true (project_session.js). */
  function refuseDuringScan() {
    if (scansToMerge === 0) return false;
    logFrontendEvent(SCAN_HOLDS_PROJECT_LINE);
    showToast(STRINGS.MAIN.SCAN_HOLDS_PROJECT, 'warning', 8000);
    return true;
  }

  return { triggerAutoScan, scanFor, addDemoFolder, addDroppedPaths, refuseDuringScan, isScanning: () => scansInFlight > 0 };
}
