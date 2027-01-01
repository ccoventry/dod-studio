// queue_repair.js
// Repairing a Master Demo Queue demo damaged partway (#15). One with a gap
// plays, and its scan covers it, up to that gap; one cut off before its end
// has lost its directory, which the console's playdemo needs (#1983). Its row's buttons
// (queue_repair_hint.js) run these. Repair saves <name>_repaired.dem next to it
// (demo_repair_manager.rs), swaps the repaired demo into the queue in its
// place, scans it, and carries the highlights' work over by their kills, as a
// split does (split_carry.js): the repaired demo holds every highlight the
// original's scan listed, at the same times, and the ones after the gap too.

import { listen } from '@tauri-apps/api/event';
import { logFrontendEvent, repairDemo } from './ipc_bridge.js';
import { repairFailedToast, repairProgressView, repairResultText } from './repair_view.js';
import { SPLIT_SHARE, nest, placed, queueProgress } from './queue_progress.js';
import { carryReport, firstMapPieceIn, keepQueuedPieceWork, matchSplitHighlights, scannedPieces, writtenAt } from './split_carry.js';
import { highlightsSetAside, keepSetAside } from './set_aside.js';
import { applyMatchedWork } from './set_aside_work.js';
import { repairSplitDoneText, repairThenSplit } from './repair_split.js';
import { splitDoneToastType } from './split_left_out.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';
import { ALREADY_REPAIRING, isAlreadyRepairing } from './repair_error.js';
import { repairCarryReport } from './repair_carry.js';
import { renameUidsInTakeIndex } from './take_index.js';
import { updateStreakVisuals } from './detail_pane.js';
import { setCutOffRepair } from './cut_off_demos.js';
import { showToast } from './toast.js';
import { durationTextMs } from './time_format.js';
import { fileNameOf, samePath } from './path_display.js';
import { swapInScanned, takeGroupPlace } from './queue_swap.js';
import { MARKS, createMarksQuestion } from './queue_marks_question.js';
import { repairedCopyStatus } from './repaired_copy.js';
import { DEMO_JOB, beginDemoJob, isDemoJobRunning, isRepairJobRunning, isRepairedOutside, refuseDemoJobDuringRescan } from './queue_demo_jobs.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;

/**
 * @param {object} app  What this needs from main.js: getDemos() the queue,
 *   removeDemo(demo) take one row out of it, scan(paths, opts) queue_scan.js's
 *   scanFor, getTakeIndex() the project's take index, and
 *   refreshQueue() redraw the queue and mark the project changed, and
 *   renderQueue() redraw it alone (a repair that found nothing to cut out
 *   takes the row's Repair away, and its greyed-out Split says why);
 *   optionally replaceInGroup(gone, replacement) demo_groups.js's
 *   replacePart, addPieces(demo, files) queue_split.js's addSplitPieces, the
 *   Add its maps a damaged row offers once its repair's maps are split
 *   (queue_repair_hint.js), and copies repaired_copy.js's checker, which
 *   learns the copy a kept repair wrote.
 */
export function createQueueRepair({
  getDemos, removeDemo, scan, getTakeIndex, refreshQueue, renderQueue,
  replaceInGroup = () => {}, addPieces = null, copies = repairedCopyStatus,
}) {
  const progress = queueProgress();

  // The new demos are in the queue now: put the original's highlight work on
  // them, and say what didn't carry, in the activity log. `written` is
  // `[{ path, index }]` (a split's Written list; a repair alone is index 0),
  // at the paths of their rows, an identical copy's among them (#2444),
  // `describe(result)` the toast and log lines for what carried, `queued` the
  // paths of those that were in the queue already, not put in by the swap's
  // own scan (queue_swap.js), whose own work stays (#2368) unless `marks`
  // (queue_marks_question.js) is ORIGINAL.
  function carryWork(original, written, describe, queued, marks) {
    const result = keepQueuedPieceWork(matchSplitHighlights(original, scannedPieces(written, getDemos())), queued);
    const renames = applyMatchedWork(original, result, { originalWins: marks === MARKS.ORIGINAL });
    [...result.carried, ...result.joined].forEach((c) => updateStreakVisuals(c.to));
    const holder = getDemos().find((d) => d.path === result.holder?.path);
    // Beside what a rescan set aside with a piece that was queued (#2368).
    if (holder) keepSetAside(holder, [...highlightsSetAside(holder), ...result.setAside]);
    renameUidsInTakeIndex(getTakeIndex(), renames);
    const report = describe(result);
    report.log.forEach((line) => logFrontendEvent(line));
    if (report.toast) showToast(report.toast.text, report.toast.type, 10000);
    refreshQueue();
  }

  // A repair that saved nothing says why; one that found nothing to cut out
  // redraws the queue, whose row then offers no Repair (repair_status.js).
  function notSaved(name, job, result) {
    const why = repairResultText(result);
    showToast(R.queueNotSaved(name, why), 'warning', 8000);
    progress.end(job, R.queueNotSaved(name, why));
    if (result?.verdict === 'not_damaged') renderQueue();
  }

  // A repair that threw says why: it failed, or one of the same demo was
  // already running and this one never started. Returns the repair's answer.
  function notRepaired(name, job, err) {
    const { text, type } = repairFailedToast(name, err);
    showToast(text, type, 8000);
    progress.end(job, text);
    return isAlreadyRepairing(err) ? ALREADY_REPAIRING : false;
  }

  // Runs `job(startedOn)`, the file it starts on, as a `kind` job (a Repair,
  // Add its repair among them, or a Repair & Split) of `demo`, which can't be
  // removed meanwhile (#2137); resolves what `job` resolves, or false when
  // Rescan Recent Sessions would open another session before it ended (#2262).
  // While a split job runs for the demo (a Split, or Add its maps) it starts
  // nothing, logs and toasts why and resolves false (not repaired): that job's
  // scan swaps the same row out, and this one's would swap it a second time. The
  // row's buttons refuse that already (queue_repair_hint.js); this covers the
  // game's damaged-demo notice too, which has no bar showing the running job,
  // so the toast is all it hears. While another repair of it runs it starts
  // nothing either and resolves ALREADY_REPAIRING: the backend refuses only
  // while the file is being written, and that repair's scan can wait behind
  // others long after, the row still in the queue (#1735). The same for a
  // Repair & Split from the Demo Analyzer or the Damaged Demos tab: during its
  // split a second repair would save a second copy.
  async function asRepairJob(demo, kind, job) {
    if (isDemoJobRunning(demo, DEMO_JOB.SPLIT)) {
      const name = fileNameOf(demo.path);
      logFrontendEvent(R.queueRepairBusySplitLog(name));
      showToast(R.queueRepairBusySplitToast(name), 'info', 8000);
      return false;
    }
    if (isRepairJobRunning(demo) || isRepairedOutside(demo)) {
      showToast(R.alreadyRunningFor(fileNameOf(demo.path)), 'info', 8000);
      return ALREADY_REPAIRING;
    }
    if (refuseDemoJobDuringRescan(demo.path)) return false;
    // Its events name the file it started on, whatever the row points at since.
    const startedOn = demo.path;
    const endJob = beginDemoJob(startedOn, kind);
    try {
      return await job(startedOn);
    } finally {
      endJob();
    }
  }

  // The original file is kept; its row goes once the repaired demo is in,
  // and its highlights' work moves to it. Resolves to the repaired demo's
  // queue entry, true when the original's row stayed (the scan was
  // cancelled or failed: the repair is saved, but not in the queue), false
  // when it was not repaired, or ALREADY_REPAIRING when another repair of it
  // was running.
  function repairQueuedDemo(demo, { update } = {}) {
    return asRepairJob(demo, DEMO_JOB.REPAIR, (startedOn) => repairOne(demo, update, startedOn));
  }

  async function repairOne(demo, update, startedOn) {
    const name = fileNameOf(demo.path);
    const line = R.queueHead(name);
    const job = progress.begin({ text: line });
    const place = { job, range: [0, 100] };
    const repairPlace = nest(place, [0, SPLIT_SHARE]);
    const report = (p) => {
      const view = repairProgressView(p);
      progress.show(job, placed(repairPlace, { pct: view.pct, text: `${line}: ${view.text}`, indeterminate: false }));
      update?.(p);
    };
    report(null);
    logFrontendEvent(R.queueStartLog(name));
    const unlisten = await listen('repair_progress', (event) => {
      if (samePath(event.payload?.path || '', startedOn)) report(event.payload.progress);
    }).catch(() => () => {});
    let result;
    try {
      result = await repairDemo(startedOn);
    } catch (err) {
      noteRepairFailed(startedOn, err);
      return notRepaired(name, job, err);
    } finally {
      unlisten();
    }
    noteRepairResult(startedOn, result);
    if (result.verdict !== 'repaired') {
      notSaved(name, job, result);
      return false;
    }
    showToast(repairResultText(result), 'success', 6000);
    return swapRepair(demo, result.written, job, nest(place, [SPLIT_SHARE, 100], `${line}: ${R.QUEUE_ADDING}`), R.queueDoneLine);
  }

  // The repaired demo at `copy` scanned in, in `demo`'s place, on `job`'s
  // line (`within` the scan's share of it), and the work carried from the
  // row that came out (queue_swap.js). Resolves as repairQueuedDemo does:
  // the copy's queue entry, or that of the identical copy that stood for it
  // (#2444), or true when the original's row was kept (never an older row of
  // the copy's: nothing was swapped). A kept row's Add its
  // repair then offers `copy`, the file this repair wrote, even when an
  // older `<name>_repaired.dem` is next to it too (repaired_copy.js).
  async function swapRepair(demo, copy, job, within, doneLine) {
    let swap = null;
    let missing = null;
    const written = [{ path: copy, index: 0 }];
    const question = createMarksQuestion(written);
    try {
      await swapInScanned({
        getDemos, removeDemo, scan,
        onMissing: (...left) => { missing = left; },
        onSwapped: (done) => {
          swap = done;
          const { from, queued, rows } = done;
          if (from) carryWork(from, writtenAt(written, rows), (r) => repairCarryReport(from, r, rows[0].path), queued, question.answer);
        },
      }, demo, [copy], {
        pickedFiles: true,
        within,
        beforeSwap: question.beforeSwap,
        // A grouped part's repaired demo is the same part (#2081): it takes
        // the original's place in its group inside the scan, before the
        // scan's match grouping would ask to group the parts again; only
        // when the swap goes ahead, and given back if it then doesn't.
        beforeGrouping: ([row]) => takeGroupPlace(replaceInGroup, demo, row),
      });
    } finally {
      if (!swap && !anyGone(missing)) copies.remember(demo.path, copy);
      endSwap(job, fileNameOf(demo.path), Boolean(swap), doneLine, keptLine({ kept: R.queueKept, button: R.QUEUE_ADD_REPAIR_BUTTON }, missing, question));
    }
    return swap?.rows[0] ?? true;
  }

  // Add its repair (#1735): `copy`, the repair already saved next to `demo`
  // (repaired_copy.js), goes in its place as a repair's would, the work
  // carried, nothing repaired again. A Cancel Scan during a repair leaves
  // the row with its repair on disk, and Repair would write a second one
  // (`_repaired-2.dem`). Resolves as repairQueuedDemo does, so Repair first
  // (#1983) can wait on it as on the row's Repair. Runs as the demo's
  // repair job, so it can't be removed meanwhile (#2137).
  function addQueuedRepair(demo, copy) {
    return asRepairJob(demo, DEMO_JOB.REPAIR, () => addRepairOne(demo, copy));
  }

  async function addRepairOne(demo, copy) {
    const name = fileNameOf(demo.path);
    const line = R.queueAddRepairHead(name);
    const job = progress.begin({ text: line });
    logFrontendEvent(R.queueAddRepairStartLog(name));
    return swapRepair(demo, copy, job, nest({ job, range: [0, 100] }, [0, 100], `${line}: ${R.QUEUE_ADDING}`), R.queueAddRepairDoneLine);
  }

  // Repair & Split for a demo both damaged and multi-map: the repair, then a
  // split of it, on one bar; the original's row goes once the pieces are in
  // and its work moves to the first map's piece, as a split's does. The
  // _repaired.dem is kept. Resolves whether the pieces took its place.
  function repairAndSplitQueuedDemo(demo, { update } = {}) {
    return asRepairJob(demo, DEMO_JOB.REPAIR_SPLIT, () => repairAndSplitOne(demo, update));
  }

  async function repairAndSplitOne(demo, update) {
    const name = fileNameOf(demo.path);
    const line = R.queueRepairSplitHead(name);
    const job = progress.begin({ text: line });
    const place = { job, range: [0, 100] };
    const jobPlace = nest(place, [0, SPLIT_SHARE]);
    const report = (view) => {
      progress.show(job, placed(jobPlace, { pct: view.pct, text: `${line}: ${view.text}`, indeterminate: false }));
      update?.(view);
    };
    logFrontendEvent(R.queueStartLog(name));
    let outcome;
    try {
      outcome = await repairThenSplit(demo.path, report);
    } catch (err) {
      return notRepaired(name, job, err);
    }
    const { result, written, already = [], cutShort = [], leftOut = [] } = outcome;
    if (!written) {
      notSaved(name, job, result);
      return false;
    }
    showToast(repairSplitDoneText(result, written, leftOut, already, cutShort), splitDoneToastType(leftOut), 6000);
    let swap = null;
    let missing = null;
    const question = createMarksQuestion(written);
    try {
      await swapInScanned({
        getDemos, removeDemo, scan,
        onMissing: (...left) => { missing = left; },
        onSwapped: (done) => {
          swap = done;
          const { from, queued, rows } = done;
          const pieces = writtenAt(written, rows);
          // A piece may be in the queue already, with work of its own
          // (queue_split.js).
          if (from) carryWork(from, pieces, (r) => carryReport(from, r, pieces.map((w) => w.path)), queued, question.answer);
        },
      }, demo, written.map((w) => w.path), {
        pickedFiles: true,
        beforeSwap: question.beforeSwap,
        within: nest(place, [SPLIT_SHARE, 100], `${line}: ${R.QUEUE_REPAIR_SPLIT_ADDING}`),
        // The original stood for its first map only (queue_split.js), so the
        // piece written for map 0 is the same part: it takes the original's
        // place in its group, as a repair's demo does (#2081); later maps'
        // pieces are rows of their own.
        beforeGrouping: (rows) => takeGroupPlace(replaceInGroup, demo, firstMapPieceIn(writtenAt(written, rows), rows)),
      });
    } finally {
      // The row's Add its maps then offers these pieces (native's split check
      // finds them, also beside an older repair's), and Add its repair the
      // copy they were split from, even when the repair took another name
      // than `<name>_repaired.dem`, all the copy check looks for by itself.
      if (!swap && !anyGone(missing)) copies.remember(demo.path, result.written);
      endSwap(job, name, Boolean(swap), (elapsed) => R.queueRepairSplitDoneLine(elapsed, written.length, leftOut.length, already.length), keptLine({ kept: R.queueRepairSplitKept, button: STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES }, missing, question));
    }
    return Boolean(swap);
  }

  // The kept line `kept(name)`, which names the row's button, or, when the
  // scan left out a file (`missing`, queue_swap.js's onMissing arguments), the
  // line saying why: deleted since, when the row offers Repair again and not
  // `button`, not added by the scan, or a queued identical copy that can't stand for it. Or the line for
  // a `question` (queue_marks_question.js) answered with Cancel.
  function keptLine({ kept, button }, missing, question) {
    if (!missing && question.answer === MARKS.CANCEL) return STRINGS.COVERED_DEMOS.marksCancelled;
    return missing ? (name) => STRINGS.MAIN.queueKeptMissing(name, button, ...missing) : kept;
  }

  // Whether a file of `missing` (keptLine's) was deleted since.
  const anyGone = (missing) => missing !== null && missing[0].length > 0;

  // The queue line's end once the new demos' scan is over: `doneLine(elapsed)`,
  // or, when the original's row was kept (queue_swap.js), a line, toast and
  // log line saying so, the line and toast `kept(name)`, which says which
  // button on the row adds what was saved.
  function endSwap(job, name, swapped, doneLine, kept) {
    const elapsed = durationTextMs(progress.ms(job));
    if (swapped) {
      progress.end(job, doneLine(elapsed));
      logFrontendEvent(R.queueEndLog(name, elapsed));
      return;
    }
    progress.end(job, kept(name));
    showToast(kept(name), 'warning', 10000);
    logFrontendEvent(R.queueKeptLog(name, elapsed));
  }

  // Repair first, before a batch or a preview, as the row's repair job (#1983).
  setCutOffRepair((demo, update) => repairQueuedDemo(demo, { update }));

  // What a damaged row's buttons run (queue_repair_hint.js), shared by the
  // queue row and Highlight Details' warning: Repair, Repair & Split and Add
  // its repair, each `(demo, update)` (Add its repair's `(demo, copy)`), and
  // Add its maps `(demo, files)` when wired.
  const rowHandlers = {
    repair: (demo, update) => repairQueuedDemo(demo, { update }),
    repairSplit: (demo, update) => repairAndSplitQueuedDemo(demo, { update }),
    addRepair: (demo, copy) => addQueuedRepair(demo, copy),
    ...(addPieces ? { addPieces } : {}),
  };

  return { repairQueuedDemo, repairAndSplitQueuedDemo, addQueuedRepair, rowHandlers };
}
