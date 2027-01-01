// queue_split.js
// Splitting a Master Demo Queue demo that recorded more than one map (#217).
// Until it's split, such a demo is used for its first map only: its
// highlights come from that map and a capture plays it like any other demo.
// Its row's Split button writes every map of a minute or more as a demo of
// its own (the Demo Auditor's Split Maps) and scans them into the queue in
// its place, so the later maps can be used too. The highlights' work moves to
// the pieces (split_carry.js). Start Capture Batch never refuses such a demo;
// it only says in the activity log that the first map is used.
// Which demos and which maps: queue_multimap.js and analyzer_multimap.js.

import { listen } from '@tauri-apps/api/event';
import { logFrontendEvent, splitDemoAuto } from './ipc_bridge.js';
import { pickedMultiMapDemos } from './queue_multimap.js';
import { SHORT_MAP_SECONDS } from './split_pane.js';
import { splitProgressView } from './split_progress.js';
import { SPLIT_SHARE, nest, placed, queueProgress } from './queue_progress.js';
import { durationTextMs } from './time_format.js';
import { carryReport, firstMapPieceIn, keepQueuedPieceWork, matchSplitHighlights, scannedPieces, writtenAt } from './split_carry.js';
import { highlightsSetAside, keepSetAside } from './set_aside.js';
import { applyMatchedWork } from './set_aside_work.js';
import { renameUidsInTakeIndex } from './take_index.js';
import { updateStreakVisuals } from './detail_pane.js';
import { showToast } from './toast.js';
import { fileNameOf, samePath } from './path_display.js';
import { swapInScanned, takeGroupPlace } from './queue_swap.js';
import { MARKS, createMarksQuestion } from './queue_marks_question.js';
import { piecesNextTo } from './split_status.js';
import { isRepairing } from './queue_repair_hint.js';
import { ALREADY_REPAIRING } from './repair_error.js';
import { alreadySentence, cutShortSentence, leftOutSentence, splitDoneToastType, splitPieces } from './split_left_out.js';
import { DEMO_JOB, beginDemoJob, isDemoJobRunning, isRepairJobRunning, refuseDemoJobDuringRescan } from './queue_demo_jobs.js';
import { STRINGS } from './strings.js';

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, removeDemo(demo) take one row out of it,
 *   scan(paths, opts) queue_scan.js's scanFor, getTakeIndex() the
 *   project's take index, refreshQueue() redraw the queue and the selected
 *   demo and mark the project changed, pickedDemosPresent()
 *   project_demos.js's missing/changed check, and replaceInGroup(gone,
 *   replacement) demo_groups.js's replacePart.
 */
export function createQueueSplit({
  getDemos, removeDemo, scan, getTakeIndex, refreshQueue, pickedDemosPresent, replaceInGroup = () => {},
}) {
  // The queue's line and bar (queue_progress.js) say how the split is going,
  // the scan of the maps it writes included (#951); `update(SplitProgress)`,
  // when given, also feeds the row's own bar.
  const progress = queueProgress();

  // The pieces are in the queue now: put the original's highlight work on
  // them, and say what didn't carry, in the activity log. `original` is the
  // row that came out (queue_swap.js), whose work is the latest; `queued` the
  // paths of pieces that were in the queue already, not put in by its scan,
  // whose own work stays (#2368): one that was there, or one written again
  // under the name of a cut-short file, whose row the scan reads again and
  // keeps the work of, or an identical copy in another folder (#2444;
  // `written` is then at that row's path). Unless `marks` (queue_marks_question.js) is ORIGINAL:
  // the user chose the original's where both have some.
  function carryWork(original, written, queued, marks) {
    const result = keepQueuedPieceWork(matchSplitHighlights(original, scannedPieces(written, getDemos())), queued);
    const renames = applyMatchedWork(original, result, { originalWins: marks === MARKS.ORIGINAL });
    [...result.carried, ...result.joined].forEach((c) => updateStreakVisuals(c.to));
    const holder = getDemos().find((d) => d.path === result.holder?.path);
    // Beside what a rescan set aside with a piece that was queued (#2368).
    if (holder) keepSetAside(holder, [...highlightsSetAside(holder), ...result.setAside]);
    renameUidsInTakeIndex(getTakeIndex(), renames);
    const report = carryReport(original, result, written.map((w) => w.path));
    report.log.forEach((line) => logFrontendEvent(line));
    if (report.toast) showToast(report.toast.text, report.toast.type, 10000);
    refreshQueue();
  }

  // Whether a repair of `demo` runs: from its row (queue_repair_hint.js) or
  // from the game's damaged-demo notice (the job registry).
  const repairRuns = (demo) => isRepairing(demo.path) || isRepairJobRunning(demo);

  // The file is kept; its row goes once the pieces are in, and its
  // highlights' work moves to them. Resolves whether it split: false too
  // when the pieces' scan was cancelled or failed, and the row stayed, and
  // 'cancelled' when the user kept the row at the question whose marks to use.
  // A second split of a demo already being split would write its pieces
  // twice (#2065). While it runs, the demo can't be removed (#2137). The
  // job registry is the one record of both, matched by pathKey.
  // Nor does one start while a repair of the demo runs, until the repaired
  // copy is scanned in: both would swap the same row out, and leave the
  // recording queued twice (#1735). That one resolves ALREADY_REPAIRING.
  async function splitQueuedDemo(demo, { update } = {}) {
    if (isDemoJobRunning(demo, DEMO_JOB.SPLIT)) return false;
    if (repairRuns(demo)) {
      showToast(STRINGS.MAIN.queueSplitBusyRepair(fileNameOf(demo.path)), 'info', 8000);
      return ALREADY_REPAIRING;
    }
    // Rescan Recent Sessions would open another session before it ended (#2262).
    if (refuseDemoJobDuringRescan(demo.path)) return false;
    // Its events name the file it started on, whatever the row points at since.
    const startedOn = demo.path;
    const endJob = beginDemoJob(startedOn, DEMO_JOB.SPLIT);
    try {
      return await splitOne(demo, update, startedOn);
    } finally {
      endJob();
    }
  }

  async function splitOne(demo, update, startedOn) {
    const name = fileNameOf(demo.path);
    const line = STRINGS.MAIN.queueSplitHead(name);
    const job = progress.begin({ text: line });
    const place = { job, range: [0, 100] };
    const splitPlace = nest(place, [0, SPLIT_SHARE]);
    const report = (p) => {
      const view = splitProgressView(p);
      progress.show(job, placed(splitPlace, { pct: view.pct, text: `${line}: ${view.text}`, indeterminate: false }));
      update?.(p);
    };
    report({ fraction: 0, stage: 'reading' });
    const unlisten = await listen('split_progress', (event) => {
      if (samePath(event.payload?.path || '', startedOn)) report(event.payload.progress);
    }).catch(() => () => {});
    let written;
    let already;
    let leftOut;
    let cutShort;
    try {
      const done = await splitDemoAuto(startedOn, SHORT_MAP_SECONDS);
      // A piece already there from an earlier split is scanned and takes
      // the work like one just written (#2368).
      written = splitPieces(done);
      ({ already = [], left_out: leftOut = [], cut_short: cutShort = [] } = done);
    } catch (err) {
      showToast(STRINGS.MAIN.queueSplitFailed(name, err), 'error', 8000);
      progress.end(job, STRINGS.MAIN.queueSplitFailed(name, err));
      return false;
    } finally {
      unlisten();
    }
    showToast(STRINGS.MAIN.queueSplitDone(name, written.map((w) => fileNameOf(w.path))) + alreadySentence(already)
      + cutShortSentence(cutShort) + leftOutSentence(leftOut, name), splitDoneToastType(leftOut), 6000);
    return swapPieces(demo, written, job, nest(place, [SPLIT_SHARE, 100], `${line}: ${STRINGS.MAIN.QUEUE_SPLIT_ADDING}`), {
      doneLine: (elapsed) => STRINGS.MAIN.queueSplitDoneLine(elapsed, leftOut.length, already.length),
    });
  }

  // The pieces `written` scanned in, in `demo`'s place, on `job`'s line
  // (`within` the scan's share of it), and the work carried from the row
  // that came out. Ends the line with `doneLine(elapsed)` and logs
  // `endLog(name, elapsed)` when given, or, when the row was kept
  // (queue_swap.js), ends it with a line, toast and log line saying so, also
  // when the scan threw. Resolves whether the pieces took its place, or
  // 'cancelled' (queue_multimap.js's jobOutcome) when the user answered
  // `question` with Cancel: Split all counts that apart from a failure.
  async function swapPieces(demo, written, job, within, { doneLine, endLog = null }) {
    const name = fileNameOf(demo.path);
    let swap = null;
    let missing = null;
    const question = createMarksQuestion(written);
    try {
      await swapInScanned({
        getDemos, removeDemo, scan,
        onMissing: (...left) => { missing = left; },
        onSwapped: (done) => {
          swap = done;
          if (done.from) carryWork(done.from, writtenAt(written, done.rows), done.queued, question.answer);
        },
      }, demo, written.map((w) => w.path), {
        pickedFiles: true,
        within,
        beforeSwap: question.beforeSwap,
        // The original stood for its first map only, so the piece written
        // for map 0 is the same part: it takes the original's place in its
        // demo group inside the scan, before the scan's match grouping would
        // ask to group the parts again (#2263), as Repair & Split's does
        // (queue_repair.js); later maps' pieces are rows of their own.
        beforeGrouping: (rows) => takeGroupPlace(replaceInGroup, demo, firstMapPieceIn(writtenAt(written, rows), rows)),
      });
    } finally {
      const elapsed = durationTextMs(progress.ms(job));
      if (swap) {
        progress.end(job, doneLine(elapsed));
        if (endLog) logFrontendEvent(endLog(name, elapsed));
      } else {
        // A piece deleted since: the row offers Split again, not Add its maps.
        // One the scan didn't add, or whose queued identical copy can't stand for
        // it, is still there, and the text says so.
        const kept = missing ? STRINGS.MAIN.queueKeptMissing(name, STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES, ...missing)
          : question.answer === MARKS.CANCEL ? STRINGS.COVERED_DEMOS.marksCancelled(name) : STRINGS.MAIN.queueSplitKept(name);
        progress.end(job, kept);
        showToast(kept, 'warning', 10000);
        logFrontendEvent(STRINGS.MAIN.queueSplitKeptLog(name, elapsed));
      }
    }
    if (!swap && question.answer === MARKS.CANCEL) return 'cancelled';
    return Boolean(swap);
  }

  // Add its maps (#1735): `files`, the pieces split_status.js found split
  // next to `demo` (its own, or its repair's), go in its place as a split's
  // would, the work carried, nothing written again. A Cancel Scan during a
  // split or a Repair & Split leaves the row with its pieces on disk, and
  // "Already split" in its Split button's place. Refused while a repair of
  // the demo runs (repairRuns): its scan would swap the same row out a second
  // time. Runs as the demo's split job, so a second one, a Split, a repair or
  // a remove waits for it (#2137).
  async function addSplitPieces(demo, files) {
    if (isDemoJobRunning(demo, DEMO_JOB.SPLIT) || !files?.length) return false;
    if (repairRuns(demo)) {
      logFrontendEvent(STRINGS.MAIN.queueAddPiecesBusyLog(fileNameOf(demo.path)));
      return false;
    }
    if (refuseDemoJobDuringRescan(demo.path)) return false;
    const endJob = beginDemoJob(demo.path, DEMO_JOB.SPLIT);
    try {
      const name = fileNameOf(demo.path);
      const line = STRINGS.MAIN.queueAddPiecesHead(name);
      const job = progress.begin({ text: line });
      logFrontendEvent(STRINGS.MAIN.queueAddPiecesStartLog(name, files.length));
      return await swapPieces(demo, piecesNextTo(demo.path, files), job,
        nest({ job, range: [0, 100] }, [0, 100], `${line}: ${STRINGS.MAIN.QUEUE_SPLIT_ADDING}`), {
          doneLine: STRINGS.MAIN.queueAddPiecesDoneLine,
          endLog: STRINGS.MAIN.queueAddPiecesEndLog,
        });
    } finally {
      endJob();
    }
  }

  // Start Capture Batch's demo check: missing or changed demos (#21), as
  // project_demos.js answers it. A picked demo with more than one map goes
  // ahead like any other, on its first map; once the batch is cleared to
  // start, the activity log names each such demo with the map captured and
  // the maps left out, or counts them when there are many.
  // `options.onProgress` counts the changed-demo check (#953).
  async function captureDemosReady(options = {}) {
    const ready = await pickedDemosPresent(options);
    if (ready === true) logFirstMapOnly(pickedMultiMapDemos(getDemos()));
    return ready;
  }

  return { splitQueuedDemo, addSplitPieces, captureDemosReady };
}

/** Past this many multi-map demos in one batch, the log counts them in one
 *  line instead of a line each. */
export const FIRST_MAP_LINES_MAX = 5;

function logFirstMapOnly(multi) {
  if (multi.length > FIRST_MAP_LINES_MAX) {
    logFrontendEvent(STRINGS.MAIN.captureFirstMapOnly(multi.length));
    return;
  }
  for (const demo of multi) {
    logFrontendEvent(STRINGS.MAIN.captureFirstMapOnlyDemo(demo.name || fileNameOf(demo.path), demo.signon_maps));
  }
}
