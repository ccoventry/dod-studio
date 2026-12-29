// finish_clips.js
//
// "When a batch finishes" (#440): after a capture batch verifies its takes,
// queue one Render Studio job per take and start it, so every clip ends up as
// one video with audio in the export folder without a Render tab visit.
//
// Deliberately not a second renderer. It stages the batch's own take folders
// through the very same `queue_render_batch` / `start_queued_render` pair the
// Render tab's Scan and Start buttons call, so the rows, Cancel/Reset, the
// `render_take_finished` -> Rendered status flip, and `.render_autosave.json`
// crash recovery all behave exactly as they do for a hand-started batch.
//
// Everything above `initFinishClips` is DOM-free so it can be unit tested
// (finish_clips.test.js); `initFinishClips` is the thin wiring to the page.

import { listen } from '@tauri-apps/api/event';
import { getRenderJobs, queueRenderBatch, removeRenderJobs, revealInExplorer } from './ipc_bridge.js';
import { handOver, isRenderInHand, pause, scanBusy, SCAN_RETRY_MS, watchRenderStarts } from './render_queue.js';
import { saidElsewhere } from './status_line.js';
import { showToast } from './toast.js';
import { notify } from './os_notifications.js';
import { STRINGS } from './strings.js';
import { JOB_STATUS } from './render_jobs.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { nvencSessionWarning } from './nvenc_sessions.js';
import { isClearRefusal } from './render_clear_refusals.js';
import { finishNeeds, lookForFfmpeg, ffmpegLastFound } from './finish_needs.js';
import { showFinishNeeds, clearFinishNeeds, noteRendered, noteDeleted } from './finish_needs_message.js';
import { renderCaptureSummary } from './capture_summary_ui.js';
import { recordsFinished, wasRecordedFinished } from './finished_recording.js';
import { captureOf } from './take_record.js';

/** Finish-codec value meaning "whatever Render Settings' own codec is". */
const FINISH_CODEC_RENDER_TAB = 'render_tab';

/**
 * The codec a batch captured in `mode` is finished with.
 *
 * `codecs` is `{ obs, video, frames }` (each a `RenderCodec` string id or
 * `render_tab`) plus the Render tab's own `renderCodec`/`renderCustomArgs`.
 * "Keep as captured" (`source_copy`) only exists for an OBS take — it is the
 * only mode whose take already carries its own audio — so it falls back to
 * the Render tab's codec for any other mode rather than queueing jobs that
 * `run_render_job` is certain to refuse.
 */
export function finishCodecFor(mode, codecs) {
  const pick = mode === 'obs' ? codecs.obs
    : mode === 'direct_to_video' ? codecs.video
      : codecs.frames;
  const renderTab = {
    codec: codecs.renderCodec || 'prores_422',
    customArgs: codecs.renderCodec === 'custom' ? (codecs.renderCustomArgs || '') : '',
  };
  if (!pick || pick === FINISH_CODEC_RENDER_TAB) return renderTab;
  if (pick === 'source_copy' && mode !== 'obs') return renderTab;
  return { codec: pick, customArgs: '' };
}

/**
 * The codec for a batch whose clips were recorded finished (#1863). The scan
 * puts Skip on each such clip whatever this is, so it is only for a layer
 * recorded beside one, which still renders; Custom with no arguments can't, and
 * must not hold up the clips.
 */
function codecBesideFinished(mode, codecs) {
  const pick = finishCodecFor(mode, codecs);
  return pick.codec === 'custom' && !pick.customArgs ? { codec: 'prores_422', customArgs: '' } : pick;
}

/**
 * The codecs Finish Clips would render with, one per capture mode, as
 * `finishCodecFor` resolves them; [] while finishing is off. `settings` is
 * `readSettings()`'s shape (`{ enabled, codecs }`).
 */
export function finishCodecsInUse(settings = readSettings()) {
  if (!settings.enabled) return [];
  return ['obs', 'direct_to_video', 'frames'].map((mode) => finishCodecFor(mode, settings.codecs).codec);
}

/** The take folders a verified batch left that Render Studio can render, once each. */
export function finishFolders(blocks) {
  const seen = new Set();
  const folders = [];
  (blocks || []).forEach((block) => {
    if (!block || !block.renderable || !block.take_folder) return;
    const key = normPath(block.take_folder);
    if (seen.has(key)) return;
    seen.add(key);
    folders.push(block.take_folder);
  });
  return folders;
}

function normPath(p) {
  return String(p || '').replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
}

/**
 * Whether a Render job came from one of `folders`. A job's `take_folder` is
 * where the scanner found the take, which is usually the `take0000` folder
 * HLAE creates *inside* the block folder the batch planned, so this is a
 * path-prefix test rather than equality.
 */
export function jobInFolders(job, folders) {
  const jobPath = normPath(job?.take_folder);
  if (!jobPath) return false;
  return folders.some((folder) => {
    const f = normPath(folder);
    return f && (jobPath === f || jobPath.startsWith(`${f}\\`));
  });
}

/** Counts of this finish's own jobs by status, out of a Render jobs snapshot. */
export function finishProgress(jobs, folders) {
  const counts = { total: 0, queued: 0, rendering: 0, finished: 0, failed: 0, cancelled: 0 };
  (jobs || []).forEach((job) => {
    if (!jobInFolders(job, folders)) return;
    counts.total += 1;
    if (job.status === JOB_STATUS.QUEUED) counts.queued += 1;
    else if (job.status === JOB_STATUS.RENDERING) counts.rendering += 1;
    else if (job.status === JOB_STATUS.FINISHED) counts.finished += 1;
    else if (job.status === JOB_STATUS.ERROR) counts.failed += 1;
    else if (job.status === JOB_STATUS.CANCELLED) counts.cancelled += 1;
  });
  counts.done = counts.finished + counts.failed + counts.cancelled;
  return counts;
}

/** The `folders` with a take still to render: no job of theirs in this jobs
 *  snapshot, or one that isn't finished. */
export function foldersLeftToRender(folders, jobs) {
  return folders.filter((folder) => {
    const own = finishProgress(jobs, [folder]);
    return own.total === 0 || own.finished < own.total;
  });
}

/**
 * Whether the Render tab has anything running, or staged by somebody else, that a new
 * batch would clobber. `ownFolders` are the takes that wait to be finished: a Scan for
 * Takes pressed as their batch ended stages them too, and they'd wait for themselves.
 */
function renderQueueBusy(jobs, ownFolders = []) {
  return (jobs || []).some((j) => j.status === JOB_STATUS.RENDERING
    || (j.status === JOB_STATUS.QUEUED && !jobInFolders(j, ownFolders)));
}

/**
 * Why a verified batch will not be finished automatically — `null` when it
 * will. `off`, `rendered_while_capturing` and `nothing` are silent (the
 * setting is off, Render While Capturing (#861) took care of every take, or
 * no take is renderable, which the verification toast already reported, also
 * of a batch cancelled before its first clip). A batch whose clips were
 * recorded finished (#1863) is never `off`: adding their sound takes seconds
 * and is all that is left to do.
 * `cancelled` and `stopped` are worth telling the user about. What the
 * renders themselves still need is `finishNeeds`' question.
 */
export function finishSkipReason({ enabled, recordedFinished, outcome, folders, renderedWhileCapturing }) {
  if (!enabled && !recordedFinished) return 'off';
  if (!folders || folders.length === 0) return 'nothing';
  // Its renders are in the Render tab already, the last ones queued after
  // this check; starting them again finds nothing left to render.
  if (renderedWhileCapturing) return 'rendered_while_capturing';
  // A cancelled batch is one the user stopped; starting minutes of encoding
  // behind it is not what stopping asked for. Its takes stay for the Render tab.
  if (outcome === 'cancelled') return 'cancelled';
  // A batch the app stopped (for lack of room, #1685), or the player after a
  // clip, is not finished behind the player's back either: its takes wait for
  // the Render tab.
  if (outcome === 'stopped') return 'stopped';
  return null;
}

/**
 * The finish step's state machine, with every side effect injected so it can
 * be tested without Tauri or a DOM.
 *
 * Requests wait in order while the Render tab is busy — a running batch, or
 * one of other takes staged but not started (starting that would start
 * somebody else's batch). The next request goes the
 * moment a jobs snapshot shows the queue idle.
 *
 * deps:
 *   queue(payload) -> Promise<summary> queue_render_batch's summary
 *                                       ({ total, clears, ... })
 *   start(summary) -> Promise<void>     hands the summary's takes over, so a
 *                                       Clear Queue in between is refused in
 *                                       its own words (#2023)
 *   inHand() -> boolean                 whether somebody else is starting, or
 *                                       about to start, what is in the list
 *   jobs() -> Promise<jobs>             the Render tab's list as it is now
 *   remove(ids) -> Promise              takes rows out of the Render tab's list
 *   wait(ms) -> Promise                 a pause while another scan holds the queue
 *   onWaiting(request)                  a request is waiting on a busy Render tab
 *   onScanning(request)                 a request is looking for its takes (#954)
 *   onStarted(total)                    a request's jobs are queued and started
 *   onProgress(counts)                  an active finish's counts changed
 *   onRenderedElsewhere(counts)         a request's takes were rendered in a batch
 *                                       with an end message of its own: by hand
 *                                       while it waited, or beside other takes
 *   onDone(counts, jobs)                every job of the active finish ended
 *   onFailed(err)                       queueing or starting failed
 *                                       (a Clear Queue in between included)
 *   onNothingFound()                    the scan found no takes after all
 */
export function createFinishController(deps) {
  const pending = [];
  let active = null; // { folders, seen, shared }: seen once a snapshot has shown its rows, shared once one showed another take in its batch
  let completed = null; // folders of the last finish that ended
  let launching = null; // the request being queued and started
  let settling = 0;
  let lastJobs = [];
  let snapshots = 0;

  const foldersOf = (requests) => requests.flatMap((request) => request.payload.render_directories);

  /** Whether the list is somebody else's for now, for `requests` that wait. */
  const taken = (requests) => settling > 0 || deps.inHand() || renderQueueBusy(lastJobs, foldersOf(requests));

  /** Reads the list as it is now, unless a snapshot says so meanwhile. */
  async function readList() {
    const before = snapshots;
    const jobs = await deps.jobs();
    if (jobs && snapshots === before) lastJobs = jobs;
  }

  /** `folders` were rendered by a batch that wasn't the finish step's, whose end the Render
   *  tab says. */
  function finishedAlready(folders) {
    launching = null;
    deps.onRenderedElsewhere(finishProgress(lastJobs, folders));
    pump();
  }

  async function launch(request) {
    const own = request.payload.render_directories;
    launching = request;
    deps.onScanning?.(request);
    let queued = null;
    try {
      // The last snapshot can be older than a Start that has since taken these rows.
      await readList();
      if (taken([request, ...pending])) {
        pending.unshift(request);
        launching = null;
        deps.onWaiting(request);
        return;
      }
      if (foldersLeftToRender(own, lastJobs).length === 0) {
        finishedAlready(own);
        return;
      }
      // Rows a scan by hand made of these takes have the Render tab's codec, and are
      // cancelled along with the rest by Cancel Queued: queued afresh, they have the
      // finish step's. The next requests' go too, or this Start would render them.
      const mine = foldersOf([request, ...pending]);
      const stale = lastJobs.filter((job) => job.status !== JOB_STATUS.FINISHED && jobInFolders(job, mine));
      if (stale.length) {
        await deps.remove(stale.map((job) => job.id));
        lastJobs = lastJobs.filter((job) => !stale.includes(job));
      }
      queued = await deps.queue(request.payload);
      await readList();
    } catch (err) {
      if (scanBusy(err)) {
        // Back in line, and the list looked at again: that scan may stage takes,
        // or a render may start, and either is waited for.
        pending.unshift(request);
        await deps.wait(SCAN_RETRY_MS);
        launching = null;
        pump();
        return;
      }
      launching = null;
      deps.onFailed(err);
      pump();
      return;
    }
    const count = queued?.total ?? 0;
    if (!count) {
      launching = null;
      deps.onNothingFound();
      pump();
      return;
    }
    // Another batch had one in hand after all, and ended while the scan looked.
    if (foldersLeftToRender(own, lastJobs).length === 0) {
      finishedAlready(own);
      return;
    }
    // Set before starting, not after: a batch of plain copies can finish
    // before start's reply comes back, and its snapshots must count.
    active = { folders: request.payload.render_directories, seen: false };
    try {
      await deps.start(queued);
    } catch (err) {
      // The jobs stay Queued in the Render tab, where Start still works.
      active = null;
      launching = null;
      deps.onFailed(err);
      pump();
      return;
    }
    launching = null;
    deps.onStarted(count);
    observe(lastJobs);
    pump();
  }

  function pump() {
    if (launching || active || pending.length === 0) return;
    if (taken(pending)) {
      deps.onWaiting(pending[0]);
      return;
    }
    launch(pending.shift());
  }

  /** A Start by somebody else was answered. The list says Queued of the rows it took for
   *  a moment more, and one it refused is nobody's again. */
  async function lookAgain() {
    settling += 1;
    await deps.wait(SCAN_RETRY_MS);
    settling -= 1;
    pump();
  }

  function observe(jobs) {
    if (!active) return;
    const counts = finishProgress(jobs, active.folders);
    // As the Render tab counts its batch: what renders, and what waits meanwhile.
    active.shared ||= jobs.some((job) => job.status === JOB_STATUS.RENDERING)
      && jobs.some((job) => [JOB_STATUS.RENDERING, JOB_STATUS.QUEUED].includes(job.status) && !jobInFolders(job, active.folders));
    if (launching) {
      active.seen ||= counts.total > 0;
      return;
    }
    if (counts.total === 0) {
      // Every row was removed from the Render tab: nothing left to report on.
      // Only once they have been seen, though — the snapshot carrying the
      // new rows can arrive after queue_render_batch's own reply does.
      if (active.seen) active = null;
      return;
    }
    active.seen = true;
    if (counts.queued + counts.rendering === 0) {
      const { folders, shared } = active;
      active = null;
      // A batch that rendered other takes too has an end of its own, which says it all.
      if (shared) {
        deps.onRenderedElsewhere(counts);
        return;
      }
      completed = folders;
      deps.onDone(counts, jobs);
      return;
    }
    deps.onProgress(counts);
  }

  return {
    /** `request` is `{ payload }`, the `queue_render_batch` payload to run. */
    request(request) {
      pending.push(request);
      pump();
    },
    /**
     * `folders` by the request that waits to finish their takes: `waiting` is
     * `[{ payload, folders }]`, and `rest` are those no request waits for.
     */
    split(folders) {
      const requests = launching ? [launching, ...pending] : pending;
      const waiting = requests.map(({ payload }) => ({ payload, folders: [] }));
      const rest = folders.filter((folder) => {
        const its = waiting.find(({ payload }) => jobInFolders({ take_folder: folder }, payload.render_directories));
        its?.folders.push(folder);
        return !its;
      });
      return { waiting: waiting.filter((one) => one.folders.length > 0), rest };
    },
    /** What `inHand` says may have changed. */
    lookAgain,
    /** Feed every `render_jobs_snapshot` payload here. */
    onJobsSnapshot(jobs) {
      lastJobs = jobs || [];
      snapshots += 1;
      // A finished batch's row reset from the Render tab is the Render tab's
      // own business again: its end-of-batch toast must not be skipped.
      if (!active && completed && renderQueueBusy(lastJobs)) completed = null;
      observe(lastJobs);
      pump();
    },
    /**
     * Whether every job in `jobs` belongs to the finish that just ended —
     * lets the Render tab skip its own end-of-batch toast when this one has
     * already said the same thing in the finish step's words.
     */
    ownsJobs(jobs) {
      if (!completed || !jobs || jobs.length === 0) return false;
      return jobs.every((j) => jobInFolders(j, completed));
    },
    isActive() {
      return !!active || !!launching || pending.length > 0;
    },
  };
}

/**
 * The footer line and toast for a finish that didn't start. Clear Queue
 * taking its takes between the queue and the Start is a warning, since
 * nothing is wrong and the takes are kept (#2023), whichever side of the
 * Start the clear landed on; any other error is an error. `setStatus` writes
 * the footer line, `show` is `showToast`.
 */
export function showFinishFailure(err, setStatus, show = showToast) {
  if (isClearRefusal(err)) {
    setStatus(STRINGS.FINISH.CLEARED_STATUS);
    show(STRINGS.FINISH.CLEARED_TOAST, 'warning', 8000);
    return;
  }
  setStatus(STRINGS.FINISH.FAILED_STATUS);
  show(STRINGS.FINISH.failedToast(err), 'error', 8000);
}

// ── Page wiring ──────────────────────────────────────────────────────────────

let controller = null;
let getExportDirsFn = null;
let getClipNamesFn = null;
let captureRunning = false;

/**
 * What the finish step will do for a batch captured in `mode`, for the
 * capture summary strip (#443): `{ enabled, codecLabel }`, with the label
 * being the codec's name as its own select shows it, resolved through the
 * Render tab's Codec when the setting says to use that. `needs` is what is
 * missing to do it at all (`finishNeeds`), null when nothing is.
 * `recordedFinished` says the batch only gets its sound added (#1863), going
 * by `setup`, its Capture Codec and commands (`codecSetup`).
 */
export function finishSummary(mode, setup) {
  const settings = readSettings();
  if (setup && recordsFinished(setup)) {
    const needs = finishNeeds({ exportDirs: exportDirsNow(), ffmpegFound: ffmpegLastFound() });
    return { enabled: true, recordedFinished: true, codecLabel: STRINGS.CAPTURE_SUMMARY.FINISH_RECORDED, needs };
  }
  if (!settings.enabled) return { enabled: false, codecLabel: '', needs: null };
  const { codec } = finishCodecFor(mode, settings.codecs);
  const needs = finishNeeds({ codec, exportDirs: exportDirsNow(), ffmpegFound: ffmpegLastFound() });
  if (codec === 'source_copy') return { enabled: true, codecLabel: STRINGS.CAPTURE_SUMMARY.FINISH_KEEP, needs };
  const option = document.querySelector(`#render-codec-select option[value="${codec}"]`)
    || document.querySelector(`#config-finish-codec-${mode === 'obs' ? 'obs' : mode === 'direct_to_video' ? 'video' : 'frames'} option[value="${codec}"]`);
  return { enabled: true, codecLabel: option?.textContent?.trim() || codec, needs };
}

/** The export folders in Render Settings now. */
function exportDirsNow() {
  return (getExportDirsFn ? getExportDirsFn() : []).filter(Boolean);
}

/** Reads the finish settings and the Render tab's shared ones from the page. */
function readSettings() {
  const value = (sel, fallback) => document.querySelector(sel)?.value || fallback;
  return {
    enabled: value('#config-finish-clips', 'off') === 'finish',
    codecs: {
      obs: value('#config-finish-codec-obs', 'source_copy'),
      video: value('#config-finish-codec-video', FINISH_CODEC_RENDER_TAB),
      frames: value('#config-finish-codec-frames', FINISH_CODEC_RENDER_TAB),
      renderCodec: value('#render-codec-select', 'prores_422'),
      renderCustomArgs: document.querySelector('#render-custom-codec-input')?.value?.trim() || '',
    },
    renderFps: parseInt(document.querySelector('#render-fps-input')?.value, 10) || 300,
    maxConcurrent: Math.min(8, Math.max(1, parseInt(document.querySelector('#render-max-concurrent-input')?.value, 10) || 2)),
    ffmpegPath: document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || null,
  };
}

/**
 * The Capture footer carries the finish step as its second phase — the same
 * status line and progress bar the capture itself used. Left alone while a
 * capture is running, which owns the footer until it ends.
 */
function setFooter(text, pct, { indeterminate = false } = {}) {
  if (captureRunning) return;
  const statusEl = document.querySelector('#batch-status');
  const container = document.querySelector('#capture-progress-container');
  const bar = document.querySelector('#capture-progress-bar');
  if (statusEl) statusEl.textContent = text;
  // The renders' own numbers.
  if (pct != null) saidElsewhere(statusEl);
  // The sliding block (#954) for the steps that can't be measured: the wait
  // for the Render tab and the scan for the new takes.
  if (container) container.classList.toggle('indeterminate', indeterminate);
  if (indeterminate) {
    if (container) container.style.display = 'block';
  } else if (pct != null) {
    if (container) container.style.display = 'block';
    if (bar) bar.style.width = `${Math.max(0, Math.min(100, Math.round(pct)))}%`;
  }
}

/** Hides the sliding block of a step that ended without progress to show. */
function hideFooterBar() {
  if (captureRunning) return;
  const container = document.querySelector('#capture-progress-container');
  if (container) container.style.display = 'none';
}

function openRenderTab() {
  switchNavTab('workspace');
  setCaptureDetailSubtab('render');
}

/** The footer, as finish_needs_message.js writes to it. */
const footer = {
  text: () => document.querySelector('#batch-status')?.textContent,
  set: (text) => setFooter(text, null),
  hideBar: hideFooterBar,
};

/** `finishNeeds` from a new look for FFmpeg, which the summary strip then
 *  shows too. A plain copy runs no FFmpeg, so it isn't looked for. */
async function finishNeedsNow(codec, exportDirs) {
  if (codec === 'source_copy') return finishNeeds({ codec, exportDirs, ffmpegFound: true });
  const ffmpegFound = await lookForFfmpeg();
  renderCaptureSummary();
  return finishNeeds({ codec, exportDirs, ffmpegFound });
}

/**
 * Called by capture_pane.js's `capture_takes_verified` handler with that
 * event's payload plus the batch's capture mode. Does nothing unless "When a
 * batch finishes" is set to finish clips or the clips were recorded finished
 * (#1863), and only says what is missing
 * while FFmpeg or the export folder is.
 */
export async function requestFinishClips(verified, captureMode) {
  if (!controller) return;
  const settings = readSettings();
  const folders = finishFolders(verified?.blocks);
  const recordedFinished = wasRecordedFinished(verified?.capture_settings);
  const reason = finishSkipReason({
    enabled: settings.enabled,
    recordedFinished,
    outcome: verified?.outcome,
    folders,
    renderedWhileCapturing: !!verified?.rendered_while_capturing,
  });
  if (reason === 'cancelled') {
    showToast(STRINGS.FINISH.SKIPPED_CANCELLED, 'info', 6000);
    return;
  }
  if (reason === 'stopped') {
    // Stop after this clip is the Clips page's, which offers to render them.
    if (verified?.ended_by !== 'after_clip') showToast(STRINGS.FINISH.SKIPPED_STOPPED, 'info', 6000);
    return;
  }
  // Render While Capturing queued the takes, or tried to: it ends here too,
  // but with something missing none of them could render.
  const renderedAlready = reason === 'rendered_while_capturing';
  if (reason && !renderedAlready) return;

  clearFinishNeeds(); // the last batch's
  const exportDirs = exportDirsNow();
  const { codec, customArgs } = (recordedFinished ? codecBesideFinished : finishCodecFor)(captureMode, settings.codecs);
  if (codec === 'custom' && !customArgs) {
    // Render While Capturing said so for each clip.
    if (!renderedAlready) showToast(STRINGS.FINISH.SKIPPED_CUSTOM_ARGS, 'warning', 8000);
    return;
  }
  // Asked before anything is queued: without either, every render would fail
  // as a row of its own, to be retried by hand once it is set. The footer says
  // so meanwhile: a pick on a drive that is gone can take seconds to answer.
  if (!renderedAlready && codec !== 'source_copy') {
    setFooter(STRINGS.FINISH_NEEDS.LOOKING_STATUS, null, { indeterminate: true });
  }
  const needs = await finishNeedsNow(codec, exportDirs);
  if (needs) {
    // Render While Capturing queues nothing without an export folder, but
    // with only FFmpeg missing each clip is a failed row by now.
    const failedRows = renderedAlready && !needs.folder;
    showFinishNeeds({ ...needs, failedRows }, folders, footer);
    return;
  }
  if (renderedAlready) return;

  const built = renderPayloadFor(folders, verified?.capture_fps, captureMode, { settings, exportDirs, recordedFinished });
  // Adding sound opens no encoder.
  const warning = recordedFinished ? '' : finishQueueWarning(built.payload);
  if (warning) showToast(warning, 'warning', 6000);
  controller.request({ payload: built.payload });
}

/**
 * The NVENC session warning for a finish batch about to be queued with
 * `payload` (`renderPayloadFor`'s), or '': its own codec only (#1853).
 */
export function finishQueueWarning(payload) {
  return nvencSessionWarning([payload.codec], payload.max_concurrent_renders);
}

/**
 * The `queue_render_batch` payload that renders `folders`, takes a batch
 * captured in `captureMode` at `captureFps`, with the finish step's codec
 * (`codecBesideFinished` for clips recorded finished, #1863) and the Render
 * tab's other settings. `{ payload }`, or `{ skip }` when it
 * can't: `no_export_dir` or `custom_args`. Render While Capturing (#861)
 * queues each take through this too, as it lands.
 */
export function renderPayloadFor(folders, captureFps, captureMode, { settings = readSettings(), exportDirs, recordedFinished = false } = {}) {
  const dirs = exportDirs || exportDirsNow();
  if (dirs.length === 0) return { skip: 'no_export_dir' };
  const { codec, customArgs } = (recordedFinished ? codecBesideFinished : finishCodecFor)(captureMode, settings.codecs);
  if (codec === 'custom' && !customArgs) return { skip: 'custom_args' };
  const fps = Number(captureFps) || 0;
  return {
    payload: {
      render_directories: folders,
      codec,
      custom_codec_args: customArgs,
      // A frame sequence is timed by this number, so it must be the rate the
      // batch captured at, not whatever the Render tab happens to show.
      fps: fps > 0 ? fps : settings.renderFps,
      // Said apart from `fps` so a take whose own file has no rate yet (one
      // rendered while the batch still runs, #2010) is logged at the rate the
      // batch records at: `fps` also stands in for the Render tab's setting.
      ...(fps > 0 ? { capture_fps: fps } : {}),
      ffmpeg_path: settings.ffmpegPath,
      export_directories: dirs,
      max_concurrent_renders: settings.maxConcurrent,
      // The same clip names (#441) the Render tab's Scan gives these takes.
      clip_names: getClipNamesFn ? getClipNamesFn(dirs) : {},
    },
  };
}

/**
 * For takes about to be rendered by hand: `payloads` queues those that wait for the
 * finish step as it would, in its codec and with their clips' names now, and `rest` are
 * the other `folders`.
 */
export function splitWaitingTakes(folders) {
  const { waiting, rest } = controller?.split(folders) ?? { waiting: [], rest: folders };
  const payloads = waiting.map(({ payload, folders: own }) => ({
    ...payload, render_directories: own, clip_names: getClipNamesFn?.(payload.export_directories) ?? payload.clip_names,
  }));
  return { payloads, rest };
}

/**
 * What the finish step would have queued `folders` with, for takes of a batch that ended
 * early and so was left to the user. `capture`: how they were captured (take_record.js).
 * Null when it can't, which a toast says.
 */
export function finishPayload(folders, { capture_fps: fps, capture_mode: mode, settings }) {
  const recordedFinished = wasRecordedFinished(settings);
  const { payload, skip } = renderPayloadFor(folders, fps, mode, { recordedFinished });
  if (skip) showToast(skip === 'custom_args' ? STRINGS.FINISH.SKIPPED_CUSTOM_ARGS : STRINGS.FINISH.SKIPPED_NO_EXPORT_DIR, 'warning', 8000);
  const warning = payload && !recordedFinished && finishQueueWarning(payload);
  if (warning) showToast(warning, 'warning', 6000);
  return payload ?? null;
}

/**
 * For takes about to be rendered by hand in the Render tab's codec: `payload` queues
 * those recorded finished (#1863), whose render only adds their sound whatever that codec
 * is, null when there are none, and `rest` are the folders of the others. `folders` are
 * those of `takes` (`{ key, folder }`) still to queue. Null when a setting stops it.
 */
export function splitFinishedTakes(folders, takes, takeIndex) {
  const settingsOf = new Map(takes.map(({ key, folder }) => [folder, captureOf(takeIndex, key)?.settings]));
  const isFinished = (folder) => wasRecordedFinished(settingsOf.get(folder));
  const mine = folders.filter(isFinished);
  if (!mine.length) return { payload: null, rest: folders };
  const payload = finishPayload(mine, { capture_mode: 'direct_to_video', settings: settingsOf.get(mine[0]) });
  return payload && { payload, rest: folders.filter((folder) => !isFinished(folder)) };
}

/** See `createFinishController`'s `ownsJobs`. */
export function finishClipsOwnsJobs(jobs) {
  return controller ? controller.ownsJobs(jobs) : false;
}

/**
 * `getExportDirs` is main.js's Render export pool; `getClipNames(exportDirs)`
 * gives each take's clip name (`take key -> name`); `onSettingsChange`
 * persists settings when one of the finish fields changes.
 */
export function initFinishClips({ getExportDirs, getClipNames, onSettingsChange } = {}) {
  getExportDirsFn = getExportDirs || null;
  getClipNamesFn = getClipNames || null;

  controller = createFinishController({
    // The scan merges into the queue (#772); the controller wants how many
    // takes it found, and its Start the Clear Queue count (#2023).
    queue: queueRenderBatch,
    jobs: getRenderJobs,
    remove: removeRenderJobs,
    wait: pause,
    start: (queued) => handOver(queued),
    inHand: isRenderInHand,
    onWaiting: () => setFooter(STRINGS.FINISH.WAITING_STATUS, null, { indeterminate: true }),
    onScanning: () => setFooter(STRINGS.FINISH.SCANNING_STATUS, null, { indeterminate: true }),
    onStarted: (total) => {
      setFooter(STRINGS.FINISH.progressStatus(0, total, 0), 0);
      showToast(STRINGS.FINISH.startedToast(total), 'info', 8000, {
        action: { label: STRINGS.FINISH.VIEW_IN_RENDER_TAB, onClick: openRenderTab },
      });
    },
    onProgress: (c) => setFooter(STRINGS.FINISH.progressStatus(c.finished, c.total, c.rendering), (c.done / c.total) * 100),
    onRenderedElsewhere: (c) => setFooter(STRINGS.FINISH.doneSummary(c.finished, c.failed, c.cancelled), 100),
    onDone: (c, jobs) => {
      const summary = STRINGS.FINISH.doneSummary(c.finished, c.failed, c.cancelled);
      setFooter(summary, 100);
      const firstOutput = (jobs || []).find((j) => j.status === JOB_STATUS.FINISHED && j.output_path)?.output_path;
      const level = c.failed > 0 ? 'error' : (c.finished > 0 ? 'success' : 'info');
      showToast(summary, level, 10000, firstOutput ? {
        action: { label: STRINGS.FINISH.OPEN_EXPORT_FOLDER, onClick: () => revealInExplorer(firstOutput).catch(() => {}) }, // revealInExplorer already toasts and logs the failure
      } : {});
      if (level === 'error') notify('error', STRINGS.NOTIFICATIONS.RENDERS_ERROR_TITLE, summary);
      else if (level === 'success') notify('renders_done', STRINGS.FINISH.NOTIFY_TITLE, summary);
    },
    onFailed: (err) => {
      showFinishFailure(err, (line) => setFooter(line, null));
      hideFooterBar();
    },
    onNothingFound: () => {
      setFooter(STRINGS.FINISH.NOTHING_FOUND, null);
      hideFooterBar();
      showToast(STRINGS.FINISH.NOTHING_FOUND, 'info');
    },
  });

  watchRenderStarts(() => controller.lookAgain());

  listen('render_jobs_snapshot', (event) => {
    controller.onJobsSnapshot(event.payload || []);
    noteRendered((folders) => foldersLeftToRender(folders, event.payload || []), footer);
  }).catch((err) => console.error('Failed to register render_jobs_snapshot listener (finish):', err));

  listen('takes_deleted', (event) => {
    noteDeleted(event.payload, (a, b) => normPath(a) === normPath(b), footer);
  }).catch((err) => console.error('Failed to register takes_deleted listener (finish):', err));

  listen('capture_status', (event) => {
    captureRunning = !!(event.payload || {}).running;
  }).catch((err) => console.error('Failed to register capture_status listener (finish):', err));

  if (onSettingsChange) {
    ['#config-finish-clips', '#config-finish-codec-obs', '#config-finish-codec-video', '#config-finish-codec-frames']
      .forEach((sel) => document.querySelector(sel)?.addEventListener('change', () => onSettingsChange()));
  }
}
