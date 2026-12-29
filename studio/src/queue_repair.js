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
import { carryReport, firstMapPieceIn, keepQueuedPieceWork, matchSplitHighlights } from './split_carry.js';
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
import { beginDemoSwap } from './demo_swap.js';
import { DEMO_JOB, beginDemoJob, refuseDemoJobDuringRescan } from './queue_demo_jobs.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;

/**
 * @param {object} app  What this needs from main.js: getDemos() the queue,
 *   removeDemo(demo) take one row out of it and replaceDemos(demos) make
 *   `demos` the queue, scan(paths, opts) main.js's
 *   triggerAutoScan, getTakeIndex() the project's take index, and
 *   refreshQueue() redraw the queue and mark the project changed,
 *   renderQueue() redraw it alone (a repair that found nothing to cut out
 *   takes the row's Repair away, and its greyed-out Split says why), and
 *   replaceInGroup(gone, replacement) demo_groups.js's replacePart.
 */
export function createQueueRepair({
  getDemos, removeDemo, replaceDemos, scan, getTakeIndex, refreshQueue, renderQueue, replaceInGroup = () => {},
}) {
  const progress = queueProgress();

  // The new demos are in the queue now: put the original's highlight work on
  // them, and say what didn't carry, in the activity log. `written` is
  // `[{ path, index }]` (a split's Written list; a repair alone is index 0),
  // `describe(result)` the toast and log lines for what carried, `queued` the
  // paths of pieces that were in the queue before the split, whose own work
  // stays (#2368).
  function carryWork(original, written, describe, queued = []) {
    const pieces = written
      .map((w) => {
        const demo = getDemos().find((d) => samePath(d.path, w.path));
        return demo && { path: demo.path, map_name: demo.map_name, streaks: demo.streaks, splitIndex: w.index };
      })
      .filter(Boolean);
    const result = keepQueuedPieceWork(matchSplitHighlights(original, pieces), queued);
    const renames = applyMatchedWork(original, result);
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

  // Runs `job(startedOn)`, the file it starts on, as a `kind` job (a Repair
  // or a Repair & Split) of `demo`, which can't be removed meanwhile (#2137);
  // resolves what `job` resolves, or false when Rescan Recent Sessions would
  // open another session before it ended (#2262).
  async function asRepairJob(demo, kind, job) {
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

  // The original file is kept; its row goes, and its highlights' work moves
  // to the repaired demo. Resolves to the repaired demo's queue entry (true
  // when its scan did not add it), false when it was not repaired, or
  // ALREADY_REPAIRING when another repair of it was running.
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
    const written = [{ path: result.written, index: 0 }];
    const endSwap = beginDemoSwap(demo, written, { getDemos, replaceDemos });
    removeDemo(demo);
    let inGroup = false;
    const keepInGroup = (demos) => {
      const repaired = demos.find((d) => samePath(d.path, result.written));
      if (repaired && !inGroup) replaceInGroup(demo, repaired);
      inGroup ||= Boolean(repaired);
    };
    showToast(repairResultText(result), 'success', 6000);
    try {
      await scan([result.written], {
        pickedFiles: true,
        within: nest(place, [SPLIT_SHARE, 100], `${line}: ${R.QUEUE_ADDING}`),
        // A grouped part's repaired demo is the same part (#2081): it takes
        // the original's place in its group inside the scan, before the
        // scan's match grouping would ask to group the parts again.
        beforeGrouping: keepInGroup,
      });
    } finally {
      const elapsed = durationTextMs(progress.ms(job));
      progress.end(job, R.queueDoneLine(elapsed));
      logFrontendEvent(R.queueEndLog(name, elapsed));
      endSwap(() => {
        // Not done yet when the scan threw before its match grouping.
        keepInGroup(getDemos());
        carryWork(demo, written, (r) => repairCarryReport(demo, r, result.written));
      });
    }
    return getDemos().find((d) => samePath(d.path, result.written)) || true;
  }

  // Repair & Split for a demo both damaged and multi-map: the repair, then a
  // split of it, on one bar; the original's row goes and its work moves to
  // the first map's piece, as a split's does. The _repaired.dem is kept.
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
    const endSwap = beginDemoSwap(demo, written, { getDemos, replaceDemos });
    removeDemo(demo);
    // A piece may be in the queue already, with work of its own
    // (queue_split.js).
    const queued = written.filter((w) => getDemos().some((d) => samePath(d.path, w.path))).map((w) => w.path);
    let inGroup = false;
    const keepInGroup = (demos) => {
      const piece = firstMapPieceIn(written, demos);
      if (piece && !inGroup) replaceInGroup(demo, piece);
      inGroup ||= Boolean(piece);
    };
    // The scan doesn't add a piece that is in the queue already.
    keepInGroup(getDemos());
    showToast(repairSplitDoneText(result, written, leftOut, already, cutShort), splitDoneToastType(leftOut), 6000);
    try {
      await scan(written.map((w) => w.path), {
        pickedFiles: true,
        within: nest(place, [SPLIT_SHARE, 100], `${line}: ${R.QUEUE_REPAIR_SPLIT_ADDING}`),
        // The original stood for its first map only (queue_split.js), so the
        // piece written for map 0 is the same part: it takes the original's
        // place in its group, as a repair's demo does (#2081); later maps'
        // pieces are rows of their own.
        beforeGrouping: keepInGroup,
      });
    } finally {
      const elapsed = durationTextMs(progress.ms(job));
      progress.end(job, R.queueRepairSplitDoneLine(elapsed, written.length, leftOut.length, already.length));
      logFrontendEvent(R.queueEndLog(name, elapsed));
      endSwap(() => {
        // Not done yet when the scan threw before its match grouping.
        keepInGroup(getDemos());
        carryWork(demo, written, (r) => carryReport(demo, r, written.map((w) => w.path)), queued);
      });
    }
    return true;
  }

  // Repair first, before a batch or a preview, as the row's repair job (#1983).
  setCutOffRepair((demo, update) => repairQueuedDemo(demo, { update }));

  return { repairQueuedDemo, repairAndSplitQueuedDemo };
}
