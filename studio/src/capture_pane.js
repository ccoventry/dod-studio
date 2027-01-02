import { ensureSteamReady } from './steam_guard.js';
import { startCaptureBatch, cancelCaptureBatch, validatePaths, calculateExportPoolSpace, capturePoolRoom, diagnoseCaptureOutputPaths, checkEngineProcesses, runningGameForBatch, launchStandaloneGame, readCfgCommands, logFrontendEvent } from './ipc_bridge.js';
import { listen } from '@tauri-apps/api/event';
import { pickPath } from './pick_path.js';
import { closeGameWithOtherSettings } from './running_game_guard.js';
import { confirmCrashMaps } from './crash_map_warnings.js';
import { confirmMissingWads, showErrorBox } from './missing_wads.js';
import { readHlPath } from './hl_path_watch.js';
import { confirmMixedMapBuilds, confirmOpenGameMapBuilds } from './map_build_confirm.js';
import { confirmNoCameraData } from './camera_data.js';
import { createBatchCancel } from './batch_cancel.js';
import { cancelCutOffRepairs, confirmCutOffDemos, cutOffStopLine, picksLostByRepair } from './cut_off_demos.js';
import { leaveOutDemosWithNoMap } from './no_map_demos.js';
import { batchStarted, batchEnded, batchPatched, batchVerified } from './batch_results.js';
import { bumpBatchSerial, batchStopped, batchChecked } from './batch_serial.js';
import { showToast } from './toast.js';
import { placesNow } from './place_names.js';
import { showBrokenPath } from './broken_path.js';
import { requestProcessGuardedLaunch } from './guarded_launch.js';
import { createListEditor } from './list_editor.js';
import { attachCommandSuggest } from './command_suggest.js';
import { refreshCfgWarnings, bannedCommandCount, batchSeeks, separateHudOn } from './cfg_warnings.js';
import { isObsConnected, obsConnectionChecked } from './obs_status.js';
import { runObsConnectionTest, launchObsAndRetry, setObsCheckListener } from './obs_connection_ui.js';
import { renderTimingDiagram } from './timing_diagram.js';
import { refreshRollFloors } from './roll_floors.js';
import { streakUid, isSkipped, markBlockCaptured } from './take_index.js';
import { captureRateOf } from './take_record.js';
import { effectiveAgrFps } from './agr_rate.js';
import { STRINGS } from './strings.js';
import { MAX_PROBLEM_PATHS_SHOWN, batchMarkedText, checkChangedProject, dispatches, pointAtQueue } from './capture_pane_logic.js';
import { askedAbout, isSameProject, leaveOutTakenBack, noteAsked } from './capture_taken_back.js';
import { notify, isNotificationEnabled } from './os_notifications.js';
import { numberField } from './number_field.js';
import { requestFinishClips, finishSummary, keepRenderSettings } from './finish_clips.js';
import { syncCommandProfileRow, getAllCommandProfiles, getActiveCommandProfile } from './command_profiles_ui.js';
import { profileState } from './command_profiles.js';
import { initCaptureSummary, renderCaptureSummary } from './capture_summary_ui.js';
import { computeRequiredCaptureBytes, bytesPerFrameFor, separateHudFactor, obsBytesPerSecond } from './capture_estimate.js';
import { readKillGaps, estimateKillGaps, wireKillGaps } from './kill_gaps_setting.js';
import { uiStatusText } from './status_line.js';
import { createCapturePrecheck } from './capture_precheck.js';
import { hookDllRefusal } from './hook_dll_check.js';
import { createCaptureProgress, endKind, completedToast, stopToast } from './capture_progress.js';
import { clipVerdictToasts, shortClipCount } from './clip_verdict_toasts.js';
import { takesShortfallToast } from './takes_shortfall_toast.js';
import { startObsDropRate } from './obs_drop_rate.js';
import { startKillfeedLayoutWarning } from './killfeed_layout_warning.js';
import { startFreezeWarning } from './freeze_warning.js';
import { startSkippedDemosLine } from './skipped_demos_line.js';
import { refreshAfterTyping } from './input_refresh.js';
import { isTestBatch } from './obs_test_flag.js';
import { isTryBusy } from './watch_in_game_logic.js';
import { takeCleanupMakesRoom, onTakesFreedSpace } from './take_cleanup.js';
import { rendersMakeRoom } from './render_while_capturing.js';
import { gigabytes } from './byte_size.js';
import { captureSpace, windowsDriveShortWarning, readWindowsDriveKeepFree, DEFAULT_KEEP_FREE_GB } from './windows_drive_setting.js';
import { syncCaptureFieldErrors } from './capture_field_errors.js';
import { startGameSizeCheck, syncGameSize } from './game_size_check.js';
import { isBatchStillRunningInGame, onGameWait } from './batch_catch_up.js';
import { batchMarkedInProject } from './batch_marks.js';
import { createBatchUntick } from './batch_untick.js';
import { isNarrowed, isOneAlone, isPicked, withJust, withOnly } from './capture_pick.js';
import { warnUnsupportedEngineBuild } from './engine_build_warning.js';

let listeningForExternalErrors = false;
let unlistenCaptureStatus = null;
let unlistenDemoLoading = null;
let unlistenFastForwardToClip = null;
let unlistenPatchingStarted = null;
let unlistenPatchingFinished = null;
// Tracks whether a batch is actively running so refreshLaunchGuard() never
// re-enables Start Capture out from under the capture_status "running" lock.
let capturingInFlight = false;
// Cancel Batch was pressed, until that batch ends.
const batchCancel = createBatchCancel({ onSilent: () => { capturingInFlight = false; refreshLaunchGuard(); } });
// Start Capture's checks before the batch (#953): while they run,
// refreshLaunchGuard() leaves Start greyed out too.
let precheck = null;
// The batch's footer line and bar (#952), with its time left (#643).
let captureProgress = null;

/** Whether a capture batch is running right now (#545's close prompt), a
 *  cancelled one included until its game has closed and its takes are checked. */
export function isCaptureRunning() {
  return capturingInFlight || !!captureProgress?.isRunning();
}

/** Whether Cancel Batch was pressed on the batch that still runs. */
export function isCaptureCancelled() {
  return batchCancel.isAsked() && isCaptureRunning();
}

/** Whether Start Capture's checks are running, before the batch's first
 *  report (#1085: the project can't change under them). */
export function isCaptureStarting() {
  return !!precheck?.isChecking();
}

// Start Capture Batch's click, once initCaptureUI has wired it.
let startCaptureClick = null;

/** Runs Start Capture Batch as its click does, every check included, for a
 *  batch Studio offers itself (batch_resume.js, #20); `one` is a highlight to
 *  capture alone. The click goes past a greyed-out Start, so not with a batch on. */
export function startCaptureFromOffer(one = null) {
  if (one) return captureOne(one);
  return startCaptureClick && !isCaptureBusy() ? startCaptureClick() : Promise.resolve();
}

async function startNarrowed(start) {
  if (!startCaptureClick || isCaptureBusy()) return;
  try {
    await start();
  } finally {
    refreshLaunchGuard(); // for what is ticked again
  }
}

/** Runs Start Capture Batch for `streak` alone, whatever is ticked. */
export const captureOne = (streak) => startNarrowed(() => withOnly(streak, startCaptureClick));

/** Runs Start Capture Batch for `streaks` and no other, as if only they were ticked. */
export const captureJust = (streaks) => startNarrowed(() => withJust(streaks, startCaptureClick));

// Whether Start stays grey: a batch runs, is being checked, or was just handed
// over and has not reported yet (Cancel Batch is on from that moment).
function holdsStart() {
  return capturingInFlight || isCaptureStarting() || document.querySelector('#cancel-batch-btn')?.disabled === false;
}

/** Whether a batch is in the way of one more: one running or about to, a
 *  cancelled one until it has ended (or gone silent, batch_cancel.js). */
export function isCaptureBusy() {
  return holdsStart() || batchCancel.isAsked();
}
// getState callback captured from initCaptureUI() so refreshLaunchGuard()
// can be called with no args from other panes (e.g. main.js after a target
// drive is added, or detail_pane.js after a streak selection changes).
let currentGetState = null;
// onSettingsChange callback captured from initCaptureUI() — main.js's
// persistAppSettings, wired here so Timing Options fields and Init/Custom
// Commands actually get written to settings.json on edit instead of only
// being saved incidentally whenever some unrelated action (e.g. browsing
// for hlae.exe) happens to also call it.
let currentOnSettingsChange = null;
// Fired after a verified capture advances highlight statuses, so the panes
// that render status (Master Queue counts, Highlight Details cards) re-render.
// Neither watches the streak objects, so without this the tables stay stale
// until the next unrelated interaction.
let currentOnStatusChange = null;
// Returns the live project-level take index object (take_key -> uid[]) owned
// by main.js, so recording into it here persists into the same object that
// gets serialized on Save Session. Null until main.js wires one up.
let currentGetTakeIndex = null;
// Fired once per batch when capture_status reports it's no longer running
// (finished, cancelled, or errored) — folder_pools.js's updateExportPoolIndicator,
// so the footer's "Capture Output Free" figure reflects what the batch just
// wrote. Previously only refreshLaunchGuard() ran here, which reads its own
// separate availableBytes for the launch-guard banner and never touched the
// footer, so it stayed stuck at its last edit-time value until something
// unrelated (editing the drive list, restarting) happened to refresh it.
// See issue #13.
let currentOnBatchFinished = null;
let unlistenTakesVerified = null;

function notifySettingsChange() {
  if (currentOnSettingsChange) currentOnSettingsChange();
}

/**
 * Settings the pipeline turns into init commands of its own, appended after
 * the user's own list. Capture FPS becomes `mirv_movie_fps <n>`, and the
 * decal flush contributes the `r_decals` pin — so each can displace a value
 * from a config file, and the warning banner is stale until it is told one
 * changed.
 *
 * Keyed by element id rather than by tab, deliberately: what makes these
 * special is that they become commands, not where they happen to sit.
 */
const FIELDS_THAT_BECOME_COMMANDS = [
  '#config-capture-fps',
  '#config-decal-flush',
];

/** Seconds of demo per frame while a batch fast-forwards (`host_framerate`),
 *  the settings' `fast_forward_speed`. Fixed, and no longer shown: batches
 *  skip straight to each clip, and fast-forward is only their fallback. */
const FAST_FORWARD_STEP = 0.05;
let fastForwardStep = FAST_FORWARD_STEP;
/** The saved value, kept as it is (settings_sync.js sets it on load). */
export function setFastForwardStep(value) {
  fastForwardStep = Number.isFinite(value) && value > 0 ? value : FAST_FORWARD_STEP;
}
export function getFastForwardStep() {
  return fastForwardStep;
}

/**
 * Re-check the game's config files against the commands a capture would apply.
 *
 * Passes the settings that decide what the pipeline appends for itself — the
 * movie fps, the decal pin — so the overrides reported are the ones a real
 * capture would really perform, not just the ones typed by hand.
 * `movie.cfg` setting `mirv_movie_fps 300` against a capture configured for 120
 * is a collision nobody typed and nobody would otherwise see.
 *
 * Called by main.js once persisted settings have landed in the DOM, whenever
 * the hl.exe path changes, by the command editors on every edit, and by the
 * settings below that the pipeline turns into commands of its own.
 */
/**
 * What the config checks weigh, as `scanGameConfigs` and `settingValues`
 * take it: the game, both command lists and the settings the pipeline turns
 * into commands of its own. The setting values view (#478) reads it too.
 */
export function configCheckRequest() {
  return {
    gamePath: document.querySelector('#hl-path-input')?.value?.trim() || '',
    initCommands: initCommands.map((c) => c.trim()).filter((c) => c.length > 0),
    // Relation and offset travel with the command: they decide which one the
    // engine reaches first, and only the first to touch a cvar displaces what
    // the configs left it at.
    customCommands: customCommands
      .filter((c) => (c?.command || '').trim())
      .map((c) => ({
        command: c.command.trim(),
        relation: c.relation === 'After' ? 'After' : 'Before',
        offset_seconds: Number(c.offsetSeconds) || 0,
      })),
    context: {
      captureFps: numberField('#config-capture-fps', 120, { integer: true, positive: true }),
      decalFlush: document.querySelector('#config-decal-flush')?.checked ?? false,
    },
  };
}

export async function refreshInitCommandWarnings() {
  const request = configCheckRequest();
  await refreshCfgWarnings(request.gamePath, request.initCommands, request.customCommands, request.context);
  // A banned command appearing or disappearing has to reach Start Capture
  // Batch immediately, not wait for some unrelated field to trigger the next
  // refreshLaunchGuard() — this scan is the only thing that would ever know.
  refreshLaunchGuard();
}

/** Generates a `session_YYYYMMDD_HHMMSS` id so each batch routes into its own
 *  output subfolder instead of colliding in the export root (mirrors dev's
 *  `chrono::Local::now().format("%Y%m%d_%H%M%S")` stamp in widgets.rs). */
function generateSessionId() {
  const now = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  return `session_${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}_${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
}

// ── Pre-Flight Disk Space Estimator ───────────────────────────────────────────

/**
 * Recomputes required-vs-available disk space and hard-locks the Launch
 * button (rather than just toasting at click time) whenever the capture
 * pool can't cover it — including the zero-drive case, which previously
 * bypassed the check entirely because `availableBytes > 0` gated the old
 * warning. Safe to call with no args once `initCaptureUI` has run; other
 * panes (main.js, detail_pane.js) call it after anything that can move
 * required/available bytes: streak selection, target drives, timing/res
 * config fields.
 */
export async function refreshLaunchGuard(state) {
  const startBtn = document.querySelector('#start-capture-btn') || document.querySelector('#start-batch-btn');
  const warningEl = document.querySelector('#disk-space-warning-banner');
  if (!startBtn) return null;
  const narrowed = isNarrowed();

  const resolvedState = state || (currentGetState ? currentGetState() : null) || { targetDrives: [], currentScannedDemos: [] };

  // Mirrors buildCapturePayload's outputDrivePool — Capture Output is the
  // sole (required) source of output directories now that Primary Media Dir
  // is gone.
  const effectiveDrivePool = (resolvedState.targetDrives || []).filter(Boolean);

  // The drives' real free space, and the part captures may use: the Windows
  // drive counts only above "Keep free on the Windows drive" (#1430), so a
  // C: below it is short of room rather than "no free space".
  let poolFree = 0;
  let room = null;
  let problemPaths = [];
  let willBeCreatedPaths = [];
  if (effectiveDrivePool.length > 0) {
    try {
      poolFree = await calculateExportPoolSpace(effectiveDrivePool);
    } catch (err) {
      console.error("Error calculating export pool space for launch guard:", err);
    }
    try {
      room = await capturePoolRoom(effectiveDrivePool);
    } catch {
      // Logged by the bridge; the real free space stands in.
    }
    // Fetched unconditionally (not just when the pool is fully unusable) so a
    // *partially* bad pool — some valid drives, some typo'd/missing ones —
    // can still be called out below instead of going silently ignored just
    // because the aggregate sum happens to clear.
    try {
      const diagnostics = await diagnoseCaptureOutputPaths(effectiveDrivePool);
      problemPaths = diagnostics.filter((d) => !d.usable);
      // Usable but not found yet: real drive, folder just hasn't been
      // created — worth a quiet FYI (mainly to catch a typo of an intended
      // *existing* folder) but not a "problem," since it's the same case
      // get_available_bytes already counts as fine.
      willBeCreatedPaths = diagnostics.filter((d) => d.usable && d.status === 'not_found');
    } catch (err) {
      console.error("Error diagnosing Capture Output paths:", err);
    }
  }

  // Sized for clips that were to be captured without the ticked ones, and that
  // is over: the refresh startNarrowed ends with is the one to show.
  if (narrowed && !isNarrowed()) return null;

  // Read once the folders have answered: a slow one gives time to correct a box.
  const preRollVal = numberField('#config-pre-roll', 5.0);
  const postRollVal = numberField('#config-post-roll', 1.0);
  const recordStartLeadVal = numberField('#config-record-start-lead', 5.0);
  const recordStopTrailVal = numberField('#config-record-stop-trail', 5.0);
  const captureFpsVal = numberField('#config-capture-fps', 120, { integer: true, positive: true });
  const resWidthVal = numberField('#config-res-width', 1280, { integer: true, positive: true });
  const resHeightVal = numberField('#config-res-height', 720, { integer: true, positive: true });
  // AGR mode writes a few KB a frame, at its own rate, and a video take is
  // compressed (#1096) — sizing either like a frame sequence would block
  // batches that fit with room to spare.
  const captureMode = document.querySelector('#config-capture-mode')?.value;
  const captureCodec = document.querySelector('#config-capture-codec')?.value;
  const agrMode = captureMode === 'agr';
  const agrFpsRaw = numberField('#config-agr-fps', 0, { integer: true, positive: true });
  // Sizing a blocked (blank) AGR batch still needs some rate.
  const agrFpsVal = effectiveAgrFps(agrFpsRaw);
  const requiredBytes = computeRequiredCaptureBytes(resolvedState.currentScannedDemos, {
    preRollSeconds: preRollVal,
    postRollSeconds: postRollVal,
    recordStartLead: recordStartLeadVal,
    recordStopTrail: recordStopTrailVal,
    captureFps: agrMode ? agrFpsVal : captureFpsVal,
    resWidth: resWidthVal,
    resHeight: resHeightVal,
    bytesPerFrame: bytesPerFrameFor(captureMode, captureCodec, resWidthVal, resHeightVal),
    // Two streams more a take with the HUD written apart from the picture.
    streamsFactor: separateHudFactor(captureMode, captureCodec, separateHudOn()),
    // An OBS take is billed by its length at its quality's rate (#1096).
    bytesPerSecond: captureMode === 'obs'
      ? obsBytesPerSecond(
        document.querySelector('#config-obs-recording-quality')?.value,
        resWidthVal,
        resHeightVal,
        numberField('#config-obs-capture-fps', 120, { integer: true, positive: true }),
      )
      : undefined,
    // Long gaps between kills recorded sped up write fewer frames (#831).
    killGaps: estimateKillGaps(readKillGaps(), batchSeeks()),
  });

  // Zero configured (or zero-space) drives must lock the button on its own —
  // `requiredBytes > availableBytes` alone would pass with requiredBytes 0.
  // Kept as two distinct booleans (not one merged "noDrivesConfigured") so
  // the warning message can tell "you haven't added anything" apart from
  // "you added something, but it doesn't resolve to a usable directory" —
  // those used to share one message, which told the user to do something
  // they'd already done.
  // Nothing selected is the most basic reason a batch cannot run, and it was
  // the one condition nothing checked: `buildCapturePayload` happily produced
  // a payload with zero streaks, so the batch started, patched nothing and
  // captured nothing. It belongs here rather than in the click handler so the
  // button is simply not live until there is something to capture.
  const selectedHighlights = (resolvedState.currentScannedDemos || []).reduce(
    (total, demo) => total + (demo.streaks || []).filter(isPicked).length,
    0
  );
  const noHighlightsSelected = selectedHighlights === 0;
  // Every capture launches hl.exe through HLAE, so with either path blank
  // Start could only fail at click time (BOTH_PATHS_REQUIRED). A first-time
  // user hit that before anything else; now the button says so up front.
  const pathsMissing = !document.querySelector('#hl-path-input')?.value?.trim()
    || !document.querySelector('#hlae-path-input')?.value?.trim();

  const { freeBytes, usableBytes: availableBytes } = captureSpace(poolFree, room);
  const noDrivesConfigured = effectiveDrivePool.length === 0;
  const noUsableSpace = !noDrivesConfigured && freeBytes === 0;
  const insufficientSpace = !noDrivesConfigured && !noUsableSpace && requiredBytes > availableBytes;
  // Set when the setting is what's short: the folders have the room.
  const keepFreeGb = readWindowsDriveKeepFree();
  const windowsDriveShort = insufficientSpace
    ? windowsDriveShortWarning({ requiredBytes, freeBytes, usableBytes: availableBytes, keepFreeGb })
    : null;
  // "Only when space is needed" (#644): finished takes on the capture drives
  // may cover the shortfall, and only the backend can tell (make_room runs
  // before the capture and stops the batch when it can't), so short of room
  // is a heads-up here, not a block.
  // Render While Capturing (#861) holds between clips for renders to free
  // room, and the backend refuses only a clip no drive could ever hold.
  const rendersRoom = insufficientSpace && rendersMakeRoom();
  const makesRoom = insufficientSpace && (rendersRoom || takeCleanupMakesRoom());
  // Pool is usable overall (at least one real drive with room) but not every
  // configured entry is — worth a heads-up, not worth blocking the batch.
  const hasPartialProblems = !noDrivesConfigured && !noUsableSpace && !insufficientSpace && problemPaths.length > 0;
  // Issue #147: surface OBS-not-reachable up front rather than failing deep
  // inside the capture engine. Reflects obs_status.js's own most recent check
  // (main.js runs it on switching into OBS mode; this module's own
  // runObsConnectionTest also runs fresh as Start Capture Batch's own
  // pre-flight, below) rather than re-querying OBS here. Warning-only, not
  // blocking: the click handler launches OBS and retries the connection
  // itself when it finds this state, so disabling the button here would
  // deny that recovery path a first click ever reaching it — OBS is not
  // expected to already be open just because dod-studio switched into OBS
  // mode or even opened at all.
  const obsMode = document.querySelector('#config-capture-mode')?.value === 'obs';
  const obsNotReady = obsMode && obsConnectionChecked() && !isObsConnected();
  // Reflects cfg_warnings.js's own most recent scan rather than fetching its
  // own — a banned command (cfg_scan::BANNED_COMMANDS) is a correctness bug
  // waiting to happen, not a resource problem, so it takes priority over
  // every check below it, OBS included.
  const bannedCount = bannedCommandCount();
  const bannedCommandsPresent = bannedCount > 0;
  // Only once something is picked to capture: a fresh install with nothing
  // set up yet is not an error screen.
  syncCaptureFieldErrors({
    hlPath: document.querySelector('#hl-path-input')?.value,
    hlaePath: document.querySelector('#hlae-path-input')?.value,
    driveCount: effectiveDrivePool.length,
    captureMode,
    agrFps: numberField('#config-agr-fps', 0, { integer: true, positive: true }),
  }, !noHighlightsSelected);
  // AGR has no default to fall back on: an AGR batch needs its own rate. The
  // backend refuses a 0 rate too (start_capture_batch_impl).
  const agrFpsMissing = agrMode && agrFpsRaw <= 0;
  const sizeWarning = syncGameSize();
  const blocked = bannedCommandsPresent || pathsMissing || agrFpsMissing || noHighlightsSelected || noDrivesConfigured || noUsableSpace || (insufficientSpace && !makesRoom);

  if (!isCaptureBusy()) {
    startBtn.disabled = blocked;
  }
  // Every change that can block Start comes through here, so the strip
  // (#443) follows it: banned commands, destinations, commands edits.
  renderCaptureSummary();

  if (warningEl) {
    // First of all, ahead of even the calm cases below: a banned command is
    // an active correctness bug, not an incomplete-but-normal state.
    if (bannedCommandsPresent) {
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = STRINGS.CAPTURE.bannedCommandsWarning(bannedCount);
      warningEl.style.display = 'block';
    } else if (pathsMissing) {
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = STRINGS.CAPTURE.PATHS_MISSING_WARNING;
      warningEl.style.display = 'block';
    } else if (agrFpsMissing) {
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = STRINGS.CAPTURE.AGR_FPS_REQUIRED_WARNING;
      warningEl.style.display = 'block';
    } else if (obsNotReady && !blocked) {
      // Start connects OBS itself, so this never hides what really greys it out.
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING;
      warningEl.style.display = 'block';
    } else if (noHighlightsSelected) {
      warningEl.style.color = 'var(--info-light)';
      warningEl.textContent = STRINGS.CAPTURE.NO_HIGHLIGHTS_SELECTED_WARNING;
      warningEl.style.display = 'block';
    } else if (noDrivesConfigured) {
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = STRINGS.CAPTURE.NO_DRIVES_CONFIGURED_WARNING;
      warningEl.style.display = 'block';
    } else if (noUsableSpace) {
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = problemPaths.length > 0
        ? STRINGS.CAPTURE.NO_USABLE_OUTPUT_FOLDER_WARNING
        : STRINGS.CAPTURE.NO_USABLE_SPACE_WARNING;
      warningEl.style.display = 'block';
    } else if (sizeWarning) {
      warningEl.style.color = 'var(--warn-orange)';
      warningEl.textContent = sizeWarning;
      warningEl.style.display = 'block';
    } else if (makesRoom) {
      warningEl.style.color = 'var(--warn-orange)';
      const heading = (rendersRoom ? STRINGS.CAPTURE.insufficientSpaceRendersMakeRoom : STRINGS.CAPTURE.insufficientSpaceMakesRoom)(gigabytes(requiredBytes), gigabytes(availableBytes));
      warningEl.textContent = availableBytes < freeBytes
        ? `${heading} ${STRINGS.WINDOWS_DRIVE.keptFreeNote(keepFreeGb ?? DEFAULT_KEEP_FREE_GB)}`
        : heading;
      warningEl.style.display = 'block';
    } else if (insufficientSpace) {
      warningEl.style.color = 'var(--danger)';
      warningEl.textContent = windowsDriveShort
        ?? STRINGS.CAPTURE.insufficientSpaceWarning(gigabytes(requiredBytes), gigabytes(availableBytes));
      warningEl.style.display = 'block';
    } else if (hasPartialProblems) {
      warningEl.style.color = 'var(--warn-orange)';
      warningEl.textContent = STRINGS.CAPTURE.partialProblemsWarning(problemPaths.length);
      warningEl.style.display = 'block';
    } else if (willBeCreatedPaths.length > 0) {
      warningEl.style.color = 'var(--info-light)';
      const shown = willBeCreatedPaths.slice(0, MAX_PROBLEM_PATHS_SHOWN).map((d) => `"${d.path}"`);
      const remaining = willBeCreatedPaths.length - MAX_PROBLEM_PATHS_SHOWN;
      if (remaining > 0) shown.push(STRINGS.CAPTURE.andNMore(remaining));
      const doesnt = willBeCreatedPaths.length === 1 ? STRINGS.CAPTURE.DOESNT_SINGULAR : STRINGS.CAPTURE.DOESNT_PLURAL;
      warningEl.textContent = shown.length === 1
        ? STRINGS.CAPTURE.willBeCreatedSingle(shown[0], doesnt)
        : STRINGS.CAPTURE.willBeCreatedMultiple(doesnt, shown.map((s) => `• ${s}`).join('\n'));
      warningEl.style.display = 'block';
    } else {
      warningEl.style.display = 'none';
      warningEl.textContent = '';
    }
    warningEl.textContent = placesNow(warningEl.textContent);
  }

  const footerRequiredEl = document.querySelector('#footer-required-space');
  if (footerRequiredEl) {
    const requiredGb = gigabytes(requiredBytes);
    footerRequiredEl.textContent = STRINGS.CAPTURE_CONFIG.footerRequiredSpace(requiredGb);
    footerRequiredEl.style.color = insufficientSpace ? 'var(--danger)' : 'var(--ok)';
  }

  return { requiredBytes, availableBytes, blocked, noHighlightsSelected, bannedCount, pathsMissing, agrFpsMissing, windowsDriveShort };
}

// ── Custom Engine Commands (Init / Before-After) ──────────────────────────────
// Local to the Batch Capture Config panel — nothing else in the app reads
// these, unlike the pinned folders and capture folders (demo_folders.js,
// folder_pools.js), which other panes read too.

let initCommands = [];
let customCommands = [];
let initCommandsEditor = null;
let customCommandsEditor = null;

/** Scrapes the current Init/Custom Commands state for settings persistence
 *  (raw, untrimmed — mirrors in-progress edits rather than the filtered
 *  shape `buildCapturePayload` sends to `start_capture_batch`). */
/** The live capture setup, for the summary strip (#443). */
function currentCaptureSetup() {
  const state = (currentGetState ? currentGetState() : null) || {};
  const codecEl = document.querySelector('#config-capture-codec');
  const mode = document.querySelector('#config-capture-mode')?.value || 'frame_sequence';
  const lists = getCommandsState();
  return {
    mode,
    codecLabel: [...(codecEl?.options ?? [])].find((o) => o.value === codecEl.value)?.textContent?.trim() || '',
    obsFps: numberField('#config-obs-capture-fps', 120, { integer: true, positive: true }),
    // 0 when empty: the strip says so rather than naming a rate.
    agrFps: numberField('#config-agr-fps', 0, { integer: true, positive: true }),
    width: numberField('#config-res-width', 1280, { integer: true, positive: true }),
    height: numberField('#config-res-height', 720, { integer: true, positive: true }),
    fps: numberField('#config-capture-fps', 120, { integer: true, positive: true }),
    // The same reading the Commands tab's profile row shows.
    commandProfile: profileState(getAllCommandProfiles(), getActiveCommandProfile(), lists),
    scheduledCount: lists.custom_commands.length,
    bannedCount: bannedCommandCount(),
    decalFlush: document.querySelector('#config-decal-flush')?.checked ?? false,
    finish: finishSummary(mode),
    destinations: (state.targetDrives || []).filter(Boolean).length > 0,
  };
}

export function getCommandsState() {
  return {
    init_commands: [...initCommands],
    custom_commands: customCommands.map(c => ({
      command: c.command,
      relation: c.relation === 'After' ? 'After' : 'Before',
      offset_seconds: c.offsetSeconds,
    })),
  };
}

/** Hydrates Init/Custom Commands state from persisted settings and
 *  re-renders both lists so they appear in the UI on boot. */
export function hydrateCommandsState(persistedInitCommands, persistedCustomCommands) {
  initCommands = Array.isArray(persistedInitCommands) ? [...persistedInitCommands] : [];
  customCommands = Array.isArray(persistedCustomCommands)
    ? persistedCustomCommands.map(c => ({
        command: c.command || '',
        relation: c.relation === 'After' ? 'After' : 'Before',
        offsetSeconds: typeof c.offset_seconds === 'number' ? c.offset_seconds : 2.0,
      }))
    : [];
  initCommandsEditor?.render();
  customCommandsEditor?.render();
}

/** Replaces both lists with a command profile's (#442). Unlike boot-time
 *  hydration, this is a change the user made, so everything that reads the
 *  lists hears about it; the caller saves settings. */
export function applyCommandsState(lists) {
  hydrateCommandsState(lists?.init_commands, lists?.custom_commands);
  refreshInitCommandWarnings();
  refreshRollFloors();
}

// ── Standalone Game Launch ───────────────────────────────────────────────────
//
// Boots HLAE against hl.exe with no demo loaded. Routes through the same
// running-process guard as the per-demo preview launchers (guarded_launch.js) —
// on conflict, the intent is parked behind the shared Preview Detector modal
// via `requestProcessGuardedLaunch` instead of duplicating that modal's
// click listeners here.

async function initStandaloneLaunchButton() {
  const btn = document.querySelector('#btn-launch-standalone-game');
  if (!btn) return;

  // Shown in every build: previews and reviews reuse a game Studio started,
  // and one started with other settings is offered a restart (#666), so
  // starting the game ahead of them is safe.

  async function performLaunch() {
    btn.disabled = true;
    const originalLabel = btn.textContent;
    btn.textContent = STRINGS.HIGHLIGHTS.LAUNCHING;
    try {
      await launchStandaloneGame();
      showToast(STRINGS.HIGHLIGHTS.LAUNCHING_HLAE_TOAST, 'info');
      warnUnsupportedEngineBuild();
    } catch {
      // Already toasted by ipc_bridge.js.
    } finally {
      btn.textContent = originalLabel;
      btn.disabled = false;
    }
  }

  btn.addEventListener('click', async () => {
    // A game started with other launch settings is closed first, if the user
    // says so (#666).
    if (!(await closeGameWithOtherSettings(null, { button: btn }))) return;
    let engineAlreadyRunning = false;
    try {
      engineAlreadyRunning = await checkEngineProcesses();
    } catch {
      // Already toasted by ipc_bridge.js — fail open rather than blocking
      // a legitimate launch just because the detector itself errored.
    }

    if (engineAlreadyRunning) {
      requestProcessGuardedLaunch(performLaunch, { button: btn });
      return;
    }

    if (!(await ensureSteamReady())) return;
    await performLaunch();
  });
}

// ── Import Config ─────────────────────────────────────────────────────────
//
// Lets a manually exec'd movie config's lines land in Initial Commands
// directly — STUFFTEXT there reliably wins over anything a config.cfg or
// movie.cfg sets, which is what makes this the alternative to relying on an
// autoexec'd movie config the pipeline never sees (see the info tooltip on
// the Initial Commands label).

function initImportCfgButton() {
  const btn = document.querySelector('#import-cfg-btn');
  if (!btn) return;

  btn.addEventListener('click', async () => {
    const picked = await pickPath({
      field: 'capture.import_cfg',
      title: STRINGS.MAIN.SELECT_MOVIE_CFG_TITLE,
      multiple: false,
      filters: [{ name: STRINGS.MAIN.CONFIG_FILTER_NAME, extensions: ['cfg'] }],
    });
    if (!picked || Array.isArray(picked)) return;

    try {
      const lines = await readCfgCommands(picked);
      if (lines.length === 0) {
        showToast(STRINGS.CAPTURE_CONFIG.IMPORTED_CFG_EMPTY_TOAST, 'info');
        return;
      }
      lines.forEach((line) => initCommandsEditor.addItem(line));
      notifySettingsChange();
      refreshInitCommandWarnings();
      showToast(STRINGS.CAPTURE_CONFIG.importedCfgToast(lines.length), 'success');
    } catch {
      // Already toasted by ipc_bridge.js.
    }
  });
}

/**
 * Every batch setting of the `start_capture_batch` payload, from the DOM and
 * `state.targetDrives`: all but `streaks` and `session_id`. Returns `null`
 * (after toasting the reason) when a required field is missing. Shared by
 * Start Capture Batch and the OBS capture test (#646), so a test clip runs
 * with exactly the settings a real batch would.
 */
export function batchSettingsPayload(state) {
  const captureFpsVal = numberField('#config-capture-fps', 120, { integer: true, positive: true });
  const obsCaptureFpsVal = numberField('#config-obs-capture-fps', 120, { integer: true, positive: true });
  // Empty is 0, which Start refuses in AGR mode (refreshLaunchGuard) and so does the backend.
  const agrFpsVal = numberField('#config-agr-fps', 0, { integer: true, positive: true });
  const preRollVal = numberField('#config-pre-roll', 5.0);
  const postRollVal = numberField('#config-post-roll', 1.0);
  const recordStartLeadVal = numberField('#config-record-start-lead', 5.0);
  const recordStopTrailVal = numberField('#config-record-stop-trail', 5.0);
  // The fast-forward step (`host_framerate`), not a setting: batches skip to
  // each clip, and fast-forward is only the fallback.
  const fastForwardSpeedVal = getFastForwardStep();

  const hlaePathVal = document.querySelector("#hlae-path-input")?.value?.trim() || "";
  const hlPathVal = document.querySelector("#hl-path-input")?.value?.trim() || "";
  const ffmpegOverridePathVal = document.querySelector("#ffmpeg-override-path-input")?.value?.trim() || null;
  const goldsrcHooksDllPathVal = document.querySelector("#goldsrc-hooks-dll-path-input")?.value?.trim() || null;

  const resWidthVal = numberField('#config-res-width', 1280, { integer: true, positive: true });
  const resHeightVal = numberField('#config-res-height', 720, { integer: true, positive: true });
  // `?? true` not `|| false`: a missing element must not silently disable
  // the flush, since nothing in the captured video would show that it had.
  const decalFlushVal = document.querySelector("#config-decal-flush")?.checked ?? false;
  // The mode select is the authority; `ffmpeg_capture` is derived from it so
  // the payload cannot describe two modes at once. The backend reconciles
  // both fields again in `normalise_capture_mode`, which is what keeps an
  // older frontend working against this build.
  const captureModeVal = document.querySelector("#config-capture-mode")?.value || "frame_sequence";
  const ffmpegCaptureVal = captureModeVal === "direct_to_video";
  const ffmpegCaptureCodecVal = document.querySelector("#config-capture-codec")?.value || "utvideo";
  const obsHostVal = document.querySelector("#config-obs-host")?.value?.trim() || "127.0.0.1";
  const obsPortVal = parseInt(document.querySelector("#config-obs-port")?.value, 10) || 4455;
  const obsPasswordVal = document.querySelector("#config-obs-password")?.value || "";
  const saveLocalPatchedCopyVal = document.querySelector("#config-save-local-patched")?.checked || false;
  const keepGameBehindVal = document.querySelector("#config-keep-game-behind")?.checked ?? true;

  const autoClearLogsVal = document.querySelector("#config-auto-clear-logs")?.checked || false;
  const autoClearTempDemosVal = document.querySelector("#config-auto-clear-temp-demos")?.checked || false;

  // Mark the fields for when the user goes to Configuration; the toast says now.
  syncCaptureFieldErrors({ hlPath: hlPathVal, hlaePath: hlaePathVal, driveCount: (state.targetDrives || []).filter(Boolean).length });
  if (!hlaePathVal || !hlPathVal) {
    showToast(STRINGS.CAPTURE.BOTH_PATHS_REQUIRED, 'error');
    return null;
  }

  // capture_directories is the physical BMP/patched-demo output pool. In
  // native/src: patch/builder/alloc.rs picks each block's folder from it,
  // patch/builder/route_links.rs links a capture link junction to its session
  // folder (the path helper_cfg.rs's cfg captures through), and the batch
  // links a `dod_pool_N` junction per entry (capture_engine/workspace.rs).
  // Output directories only, NEVER state.scanPaths (the demo *source* files):
  // a junction to a .dem file aborts the batch. Set in Capture Output; no fallback.
  const outputDrivePool = (state.targetDrives || []).filter(Boolean);

  if (outputDrivePool.length === 0) {
    showToast(STRINGS.CAPTURE.NO_CAPTURE_OUTPUT_DIR, 'error');
    return null;
  }

  // Blank rows (added via "+ Add" but never filled in) are dropped rather
  // than sent as no-op console commands.
  const initCommandsPayload = initCommands.map(c => c.trim()).filter(c => c.length > 0);
  const customCommandsPayload = customCommands
    .filter(c => c.command && c.command.trim().length > 0)
    .map(c => ({
      command: c.command.trim(),
      relation: c.relation === 'After' ? 'After' : 'Before',
      offset_seconds: c.offsetSeconds,
    }));

  return {
    hlae_path: hlaePathVal,
    game_path: hlPathVal,
    ffmpeg_override_path: ffmpegOverridePathVal,
    goldsrc_hooks_dll_path: goldsrcHooksDllPathVal,
    resolution_width: resWidthVal,
    resolution_height: resHeightVal,
    decal_flush: decalFlushVal,
    ffmpeg_capture: ffmpegCaptureVal,
    ffmpeg_capture_codec: ffmpegCaptureCodecVal,
    capture_mode: captureModeVal,
    obs_host: obsHostVal,
    obs_port: obsPortVal,
    obs_password: obsPasswordVal,
    obs_recording_quality: document.querySelector('#config-obs-recording-quality')?.value || '',
    save_local_patched_copy: saveLocalPatchedCopyVal,
    keep_game_behind: keepGameBehindVal,
    pre_roll_seconds: preRollVal,
    post_roll_seconds: postRollVal,
    capture_directories: outputDrivePool,
    capture_fps: captureFpsVal,
    obs_capture_fps: obsCaptureFpsVal,
    agr_fps: agrFpsVal,
    drives: state.targetDrives || [],
    record_start_lead: recordStartLeadVal,
    record_stop_trail: recordStopTrailVal,
    fast_forward_speed: fastForwardSpeedVal,
    kill_gaps: readKillGaps(),
    auto_clear_logs: autoClearLogsVal,
    auto_clear_temp_demos: autoClearTempDemosVal,
    init_commands: initCommandsPayload,
    custom_commands: customCommandsPayload,
  };
}

/** Render While Capturing's hold line on the footer (`captureProgress.setRoom`). */
export function showCaptureRoomLine(room) {
  captureProgress?.setRoom(room);
}

/**
 * Render While Capturing (#861): a take of the running batch has settled and
 * is about to be queued for rendering. Its highlights go Captured and the
 * take index learns it now, before the render: the render's clip name and
 * its Rendered mark both resolve through the index, and the take may be
 * deleted before the batch's own verification looks. `clip` is a
 * `capture_clip_ready` payload; one from another batch is ignored.
 */
export function markClipCaptured(clip) {
  const dispatch = clip && dispatches.of(clip.session_id);
  if (!dispatch) return;
  const takeIndex = currentGetTakeIndex ? currentGetTakeIndex() : null;
  pointAtQueue(dispatch, currentGetState?.()?.currentScannedDemos);
  const { advanced, markCleared } = markBlockCaptured(clip, dispatch, takeIndex);
  if (checkChangedProject({ advanced, markCleared, captured: 1 }, dispatch) && currentOnStatusChange) currentOnStatusChange();
}

export function initCaptureUI(getState, onSettingsChange, onStatusChange, getTakeIndex, onBatchFinished, pickedDemosPresent) {
  const startBtn = document.querySelector('#start-capture-btn') || document.querySelector('#start-batch-btn');
  const cancelBtn = document.querySelector('#cancel-batch-btn');
  const statusEl = document.querySelector('#batch-status');
  const progressContainer = document.querySelector('#capture-progress-container');

  // No "keep the game focused" reminder: every batch turns on
  // ds_capture_run_in_background, so a game behind other windows or minimised
  // fast-forwards at full speed (#701, #722).
  const setBatchRunning = (running) => {
    if (progressContainer && running) progressContainer.style.display = 'block';
  };

  currentGetState = getState;
  precheck = createCapturePrecheck({ startBtn, statusEl, progressContainer, refreshStart: () => refreshLaunchGuard() });
  // Start was refused for a game that was still open, and it has closed.
  onGameWait(() => {
    if (!isBatchStillRunningInGame()) precheck.takeBack(STRINGS.BATCH_CATCH_UP.STILL_RUNNING_NOT_STARTED);
  });
  captureProgress = createCaptureProgress({ statusEl, container: progressContainer, log: logFrontendEvent });
  startObsDropRate({ el: document.querySelector('#obs-drop-rate'), listen, toast: (text) => showToast(text, 'warning', 12000) });
  startKillfeedLayoutWarning({ el: document.querySelector('#killfeed-layout-warning'), listen, toast: (text) => showToast(text, 'warning', 20000) });
  startFreezeWarning({ el: document.querySelector('#game-freeze-warning'), listen, toast: (text) => showToast(text, 'warning', 20000) });
  startSkippedDemosLine({ el: document.querySelector('#skipped-demos-warning'), listen, toast: (text) => showToast(text, 'warning', 20000) });
  initCaptureSummary(currentCaptureSetup);
  currentOnSettingsChange = onSettingsChange || null;
  currentOnStatusChange = onStatusChange || null;
  currentGetTakeIndex = getTakeIndex || null;
  currentOnBatchFinished = onBatchFinished || null;

  initCommandsEditor = createListEditor({
    container: document.querySelector('#init-commands-list'),
    getItems: () => initCommands,
    fields: [{
      key: 'value', type: 'text', primitive: true, placeholder: STRINGS.CAPTURE_CONFIG.INIT_COMMAND_PLACEHOLDER,
      enhance: (input) => attachCommandSuggest(input, { scheduled: false, seeks: batchSeeks }),
    }],
    onChange: () => {
      // Before the save, so a profile this list now matches is saved as the
      // active one.
      syncCommandProfileRow();
      notifySettingsChange();
      // Typing a command here can silence a line in the user's own config, and
      // this is the moment they can still see both.
      refreshInitCommandWarnings();
    },
  });

  customCommandsEditor = createListEditor({
    container: document.querySelector('#custom-commands-list'),
    getItems: () => customCommands,
    fields: [
      {
        key: 'command', type: 'text', placeholder: STRINGS.CAPTURE_CONFIG.CUSTOM_COMMAND_PLACEHOLDER,
        enhance: (input) => attachCommandSuggest(input, { scheduled: true, seeks: batchSeeks }),
      },
      { key: 'relation', type: 'select', options: STRINGS.CAPTURE_CONFIG.CUSTOM_COMMAND_RELATION_OPTIONS },
      { key: 'offsetSeconds', type: 'number', step: 0.1, min: 0, width: '70px' },
    ],
    onChange: () => {
      syncCommandProfileRow();
      notifySettingsChange();
      // These run last of all — after the configs and after the init commands —
      // and are the only place a cvar changes partway through a capture.
      refreshInitCommandWarnings();
      // A Scheduled Command offset is one of the terms the roll floors are
      // built from, so moving one can move the floor.
      refreshRollFloors();
    },
  });

  setObsCheckListener(() => refreshLaunchGuard());
  initStandaloneLaunchButton();
  initImportCfgButton();

  // The pipeline turns some settings into init commands, so the warnings go
  // stale when one changes -- including by undo, which fires no 'change'
  // until blur (#535).
  FIELDS_THAT_BECOME_COMMANDS.forEach((sel) => {
    refreshAfterTyping(document.querySelector(sel), refreshInitCommandWarnings);
  });

  const addInitCommandBtn = document.querySelector('#add-init-command-btn');
  if (addInitCommandBtn) {
    addInitCommandBtn.addEventListener('click', () => {
      initCommandsEditor.addItem('');
    });
  }

  const addCustomCommandBtn = document.querySelector('#add-custom-command-btn');
  if (addCustomCommandBtn) {
    addCustomCommandBtn.addEventListener('click', () => {
      customCommandsEditor.addItem({ command: '', relation: 'Before', offsetSeconds: 2.0 });
    });
  }

  // Any config field that feeds computeRequiredCaptureBytes recomputes the
  // hard launch guard on change, so the Start button's disabled state stays
  // live instead of only being checked at click time. These (plus the rest
  // of the Timing Options tab, which doesn't feed the guard) also persist to
  // settings.json on edit — previously nothing wired them to a save at all,
  // so values only survived a restart by coincidence, if some unrelated
  // action (e.g. browsing for hlae.exe) happened to save afterward.
  // Start-lead/stop-trail belong in this list too: they define the recorded
  // window, so they change the disk estimate the guard is built on.
  ['#config-res-width', '#config-res-height', '#config-ffmpeg-capture',
   '#config-pre-roll', '#config-post-roll', '#config-capture-fps',
   '#config-record-start-lead', '#config-record-stop-trail', '#config-agr-fps'].forEach(selector => {
    const el = document.querySelector(selector);
    if (el) el.addEventListener('input', () => { refreshLaunchGuard(); notifySettingsChange(); });
  });
  // AGR mode sizes a batch in KB rather than GB, so switching mode moves the
  // disk estimate too.
  document.querySelector('#config-capture-mode')?.addEventListener('change', () => refreshLaunchGuard());
  // The codec changes what a video take is billed at (#1096).
  document.querySelector('#config-capture-codec')?.addEventListener('change', () => refreshLaunchGuard());
  // OBS takes are billed by quality and OBS fps (#1096).
  document.querySelector('#config-obs-recording-quality')?.addEventListener('change', () => refreshLaunchGuard());
  document.querySelector('#config-obs-capture-fps')?.addEventListener('change', () => refreshLaunchGuard());
  // Same missing-wiring bug as the rest of this function, just on the OBS
  // connection fields and the capture-mode selector — all three read at
  // capture/save time but never saved on their own change, so edits looked
  // like they took but silently reverted on the next launch/refresh.
  ['#config-obs-host', '#config-obs-port', '#config-obs-password', '#config-obs-exe-path', '#config-obs-capture-fps'].forEach(selector => {
    const el = document.querySelector(selector);
    if (el) el.addEventListener('input', () => notifySettingsChange());
  });
  document.querySelector('#config-obs-recording-quality')
    ?.addEventListener('change', () => notifySettingsChange());
  // Keeps the Timings tab's visual timeline (#150) in step with whichever
  // of these four fields was just edited.
  ['#config-pre-roll', '#config-post-roll', '#config-record-start-lead',
   '#config-record-stop-trail'].forEach(selector => {
    document.querySelector(selector)?.addEventListener('input', renderTimingDiagram);
  });
  wireKillGaps(() => { refreshLaunchGuard(); notifySettingsChange(); });
  renderTimingDiagram();
  // Checkboxes read by persistAppSettings/buildCapturePayload but with no
  // change listener of their own — same missing-wiring bug as the Timing
  // Options fields above, just on Path Routing / Capture Output checkboxes.
  ['#config-auto-clear-logs',
   '#config-auto-clear-temp-demos', '#config-save-local-patched',
   '#config-notify-patching', '#config-notify-demo-loading', '#config-notify-between-clips',
   '#config-notify-captures-done', '#config-notify-renders-done', '#config-notify-error',
   '#config-keep-game-behind', '#config-decal-flush',
   // A <select> fires `change`, not `input` — it belongs here rather than in
   // the list above, which is wired for text/number/checkbox inputs.
   '#config-capture-codec', '#config-capture-mode'].forEach(selector => {
    const el = document.querySelector(selector);
    if (el) el.addEventListener('change', () => notifySettingsChange());
  });
  // Only read at capture time (buildCapturePayload), same as the checkboxes
  // above, but previously not part of AppSettings at all — reset to default
  // every restart.
  refreshLaunchGuard();
  startGameSizeCheck(() => refreshLaunchGuard());

  // An error box shown by the game or HLAE after a preview or Launch Game,
  // read by the backend (native::sys::dialogs). A batch reports its own
  // through capture_status instead.
  if (!listeningForExternalErrors) {
    listeningForExternalErrors = true;
    // The missing-WAD Fatal Error names the WAD and offers it (#1592).
    listen('external_error', (event) => {
      showErrorBox(event.payload, readHlPath);
    });
    // Deleted takes free space on the Destinations drives: "Capture Output
    // Free" reads it again (the backend's free-space cache is already dropped).
    // currentOnBatchFinished is that figure's refresh (see its declaration).
    onTakesFreedSpace(listen, () => {
      refreshLaunchGuard();
      if (currentOnBatchFinished) currentOnBatchFinished();
    });
  }

  // The batch goes on, so Cancel can be pressed again. One that ended before
  // its cancel failed has nothing left to cancel.
  const cancelFailed = () => {
    if (!batchCancel.isAsked()) return;
    batchCancel.over();
    if (cancelBtn) cancelBtn.disabled = false;
  };

  if (!unlistenCaptureStatus) {
    listen('capture_status', (event) => {
      const payload = event.payload || {};
      // An OBS capture test's clip (#646) or a Test Capture (#2113):
      // progress only. The test says how it ended, and Last Batch keeps the
      // user's last batch.
      const testBatch = isTestBatch();
      if (payload.running) {
        batchCancel.heard();
        // The batch forgets a Cancel sent before it had claimed its start.
        if (batchCancel.isAsked() && !isCaptureRunning()) cancelCaptureBatch().catch(cancelFailed);
        // The first running report of a batch: the last one's results go.
        // A Cancel clears capturingInFlight before the takes are checked,
        // and that check still reports as running: it is the same batch.
        if (!capturingInFlight && !captureProgress.isRunning()) { bumpBatchSerial(); if (!testBatch) batchStarted(); }
        capturingInFlight = true;
        setBatchRunning(true);
        captureProgress.update(payload);
        if (startBtn) startBtn.disabled = true;
        // The game has closed once the takes are checked: nothing to cancel,
        // and nothing more to cancel on a batch that is stopping.
        if (cancelBtn) cancelBtn.disabled = payload.stage === 'checking' || batchCancel.isAsked();
      } else {
        capturingInFlight = false;
        batchStopped(!testBatch && payload.no_take_check !== true); // the close prompt's cancel waits for the take check's marks (#1981)
        batchCancel.over();
        // The line says how it ended; the toasts below say it too.
        captureProgress.end(payload);
        setBatchRunning(false);
        if (cancelBtn) cancelBtn.disabled = true;
        refreshLaunchGuard();
        if (testBatch) return;
        if (currentOnBatchFinished) currentOnBatchFinished();
        const kind = endKind(payload);
        batchEnded(kind, uiStatusText(payload.status), { noTakeCheck: payload.no_take_check === true });

        if (kind === 'error') {
          // Without the engine's pointers at the log (#534); the log has them.
          const errorBody = STRINGS.CAPTURE.captureErrorToast(uiStatusText(payload.status) || STRINGS.CAPTURE.CAPTURE_ERROR_STATUS_DEFAULT);
          showToast(errorBody, "error");
          notify('error', STRINGS.NOTIFICATIONS.CAPTURES_ERROR_TITLE, placesNow(errorBody));
        } else if (kind !== 'completed') {
          const t = stopToast(kind, payload); showToast(t.text, t.type, t.ms);
          if (t.notifyTitle) notify('error', t.notifyTitle, t.text);
        } else {
          // Success only when every clip landed whole (#1401).
          const done = completedToast(payload);
          showToast(done.text, done.type);
          notify('captures_done', STRINGS.NOTIFICATIONS.CAPTURES_DONE_TITLE, done.text);
        }
      }
    }).then(unlistenFn => {
      unlistenCaptureStatus = unlistenFn;
    }).catch(err => {
      console.error("Failed to register capture_status listener:", err);
    });
  }

  // Per-demo progress, from the engine's own DEMO_START console marker, which
  // -condebug produces on every launch. clips_so_far is computed server-side
  // (capture_manager.rs), so this listener does no running-total bookkeeping
  // of its own.
  if (!unlistenDemoLoading) {
    listen('capture_demo_loading', (event) => {
      const payload = event.payload || {};
      // The upcoming "fast-forwarding to clip 1" toast carries the same
      // title plus more detail — skip this one so they don't double up,
      // when that notification is actually on to cover it.
      if (isNotificationEnabled('between_clips') || isTestBatch()) return;
      notify(
        'demo_loading',
        STRINGS.NOTIFICATIONS.demoLoadingTitle(payload.index, payload.total),
        STRINGS.NOTIFICATIONS.demoLoadingBody(payload.clip_count, payload.clips_so_far, payload.total_batch_clips)
      );
    }).then(unlistenFn => {
      unlistenDemoLoading = unlistenFn;
    }).catch(err => {
      console.error("Failed to register capture_demo_loading listener:", err);
    });
  }

  // Fast-forward-to-clip progress, from the engine's own NEXT_CLIP console
  // marker — same console-log source as demo-loading above. Fires for
  // clip 1 too (see the demo-loading listener's own suppression above).
  if (!unlistenFastForwardToClip) {
    listen('capture_fast_forward_to_clip', (event) => {
      if (isTestBatch()) return;
      const payload = event.payload || {};
      notify(
        'between_clips',
        STRINGS.NOTIFICATIONS.demoLoadingTitle(payload.demo_index, payload.demo_total),
        STRINGS.NOTIFICATIONS.fastForwardToClipBody(payload.clip_index, payload.clip_count_this_demo, payload.clips_so_far, payload.total_batch_clips)
      );
    }).then(unlistenFn => {
      unlistenFastForwardToClip = unlistenFn;
    }).catch(err => {
      console.error("Failed to register capture_fast_forward_to_clip listener:", err);
    });
  }

  // Patching phase start/end -- one toast each, not per-demo (see
  // capture_demo_loading above for the per-demo one).
  if (!unlistenPatchingStarted) {
    listen('capture_patching_started', (event) => {
      const { total = 0, why } = event.payload || {};
      notify('patching', STRINGS.NOTIFICATIONS.patchingStartedTitle(total), STRINGS.NOTIFICATIONS.PATCHING_STARTED_BODY);
      // Whatever the notification's own setting: the batch runs another way
      // than it normally does. Last Batch keeps the reason.
      if (why && !isTestBatch()) batchPatched(why);
      if (why) showToast(STRINGS.CAPTURE.patchedInstead(why), 'warning', 12000);
    }).then(unlistenFn => {
      unlistenPatchingStarted = unlistenFn;
    }).catch(err => {
      console.error("Failed to register capture_patching_started listener:", err);
    });
  }
  if (!unlistenPatchingFinished) {
    listen('capture_patching_finished', (event) => {
      const total = (event.payload || {}).total || 0;
      notify('patching', STRINGS.NOTIFICATIONS.PATCHING_FINISHED_TITLE, STRINGS.NOTIFICATIONS.patchingFinishedBody(total));
    }).then(unlistenFn => {
      unlistenPatchingFinished = unlistenFn;
    }).catch(err => {
      console.error("Failed to register capture_patching_finished listener:", err);
    });
  }

  // Post-batch take verification: advances each verified highlight to Captured.
  if (!unlistenTakesVerified) {
    listen('capture_takes_verified', (event) => {
      const payload = event.payload || {};
      const dispatch = dispatches.of(payload.session_id);
      pointAtQueue(dispatch, currentGetState?.()?.currentScannedDemos);
      batchVerified(payload, dispatch);
      const blocks = payload.blocks || [];
      const total = payload.total_count ?? blocks.length;
      const captured = payload.captured_count ?? 0;
      const renderable = payload.renderable_count ?? 0;

      const takeIndex = currentGetTakeIndex ? currentGetTakeIndex() : null;

      let advanced = 0;
      // A hand-set Captured confirmed on disk: no status change, but the
      // set-by-hand mark goes (#105).
      let markCleared = false;
      blocks.forEach(block => {
        if (!block.captured) return;
        // The batch's settings ride once on the payload, not on every block.
        const withSettings = { ...block, capture_settings: payload.capture_settings };
        const marked = markBlockCaptured(withSettings, dispatch, takeIndex, payload.capture_fps);
        advanced += marked.advanced;
        markCleared ||= marked.markCleared;
      });

      batchChecked();
      if (total === 0) return;

      // The captured highlights are done: untick them (short ones stay), one in no row while a Split moves it too.
      if (dispatch && !dispatch.oneAlone) {
        createBatchUntick({
          getDemos: () => dispatch.streaks.map((streak, i) => ({ path: dispatch.demoPaths[i], streaks: [streak] })),
          onSelectionChange: () => { if (currentOnStatusChange) currentOnStatusChange(); },
        }).apply({
          streak_uids: dispatch.streaks.map((streak, i) => streakUid(dispatch.demoPaths[i], streak)),
          blocks,
        });
      }

      if (checkChangedProject({ advanced, markCleared, captured }, dispatch)) {
        // Both tables read status, and neither re-renders on its own.
        if (currentOnStatusChange) currentOnStatusChange();
      }
      // Until saved, the next start makes the marks again. A batch this page
      // didn't send has none yet.
      if (dispatch) batchMarkedInProject(payload.session_id);

      const marked = batchMarkedText(dispatch);
      if (captured < total) {
        // An info toast when a Cancel is all that left clips without a take (#1434).
        const toast = takesShortfallToast(payload, captured, total);
        showToast(`${toast.text}${marked}`, toast.type);
      } else if (renderable < total) {
        showToast(`${STRINGS.CAPTURE.takesRenderStudioMiss(captured, total, total - renderable)}${marked}`, 'info');
      } else if (shortClipCount(payload) === 0) {
        // A short clip's own warning toast follows; "all verified" would contradict it.
        showToast(`${STRINGS.CAPTURE.allTakesVerified(total)}${marked}`, 'success');
      }
      // Which highlights the game's failed and short clips are (#1401).
      clipVerdictToasts(payload, dispatch).forEach((t) => showToast(t.text, t.type, 12000));

      // "When a batch finishes" (#440) — a no-op unless that is set to finish
      // clips. After the status flip above, so the take index already maps
      // each take back to its highlights when its render lands.
      requestFinishClips(payload, dispatch?.captureMode);
    }).then(unlistenFn => {
      unlistenTakesVerified = unlistenFn;
    }).catch(err => {
      console.error("Failed to register capture_takes_verified listener:", err);
    });
  }

  /**
   * Reads every Batch Capture Config field from the DOM plus the given
   * cross-pane `state` (target drives) and assembles the
   * `start_capture_batch` IPC payload, with the selected highlights of
   * `demos`, the picked demos the batch captures (#2228). Returns `null`
   * (after toasting the reason) if a required field is missing — callers
   * must check for that before proceeding.
   */
  function buildCapturePayload(state, demos) {
    const selectedStreaks = [];
    // Index-aligned with selectedStreaks — the owning demo's path, needed to
    // derive each streak's durable uid (streakUid takes demoPath + streak)
    // for the take index below.
    const selectedDemoPaths = [];
    if (demos) {
      demos.forEach(demo => {
        if (demo.streaks) {
          demo.streaks.forEach(streak => {
            // Opt-in model (detail_pane.js) — see computeRequiredCaptureBytes above.
            // A Skip highlight is locked out even if something ticked it (#44).
            if (isPicked(streak) && !isSkipped(streak)) {
              selectedStreaks.push(streak);
              selectedDemoPaths.push(demo.path);
            }
          });
        }
      });
    }

    // Remembered so the post-batch take verification can map each block's
    // source_streak_indices back to these exact live streak objects — the
    // backend preserves this array's order, so index N here is index N there.
    const sessionId = generateSessionId();
    const settings = batchSettingsPayload(state);
    if (!settings) return null;
    // kill_gaps: the take labels name the speed sped-up gaps played at (#831).
    const dispatch = { sessionId, streaks: selectedStreaks, demoPaths: selectedDemoPaths, kill_gaps: settings.kill_gaps };
    dispatches.add(dispatch);
    // The finish step (#440) picks its codec by the mode this batch used.
    dispatch.captureMode = settings.capture_mode;
    // A clip captured alone was not taken for its tick, so its tick stays.
    dispatch.oneAlone = isOneAlone();
    dispatch.byTick = !isNarrowed();
    // The rate the mode really records at, for the take's capture history (#439).
    dispatch.captureFps = captureRateOf(settings.capture_mode, settings);
    return {
      ...settings,
      streaks: selectedStreaks,
      one_alone: dispatch.oneAlone,
      // Recorded in the batch's manifest, so a batch that outlives Studio can
      // still be mapped back to these highlights when it reopens (#545).
      streak_uids: selectedStreaks.map((streak, i) => streakUid(selectedDemoPaths[i], streak)),
      project_path: state.projectPath || null,
      session_id: sessionId,
    };
  }

  if (startBtn) {
    startCaptureClick = async () => {
      if (precheck.isChecking()) return;
      precheck.begin();
      try {
        await runChecksAndStart();
      } finally {
        // A check that threw, or returned without saying why.
        precheck.stop();
      }
    };
    startBtn.addEventListener('click', startCaptureClick);

    // Start Capture Batch's checks, in order, each on the footer line (#953).
    // A check that stops the batch calls precheck.stop() with the reason its
    // toast gives; one that passes everything hands over to the batch.
    const runChecksAndStart = async () => {
      let state = getState ? getState() : { scanPaths: [], targetDrives: [], currentScannedDemos: [] };
      // A Split or Repair that ended since the click put other rows in the queue (#1735).
      // Another project opened meanwhile is not what Start was pressed for.
      const readQueueAgain = () => {
        const now = getState?.();
        if (now && isSameProject(state, now)) state = now;
      };
      // Shows `text` as a toast and on the line, and brings Start back.
      const stopWith = (text) => {
        showToast(text, 'error');
        precheck.stop(text);
      };

      // A batch from before Studio closed may still be capturing in the open
      // game, and a new one would run in that game and stop it (#20).
      if (isBatchStillRunningInGame()) {
        stopWith(STRINGS.BATCH_CATCH_UP.STILL_RUNNING_NOT_STARTED);
        return;
      }
      // A Watch in Game or Test Capture still starting would send its batch
      // into this one's game (#2113).
      if (isTryBusy()) return stopWith(STRINGS.WATCH_IN_GAME.CAPTURE_WAITS_FOR_TRY);
      // Before any slow step, which a batch refused for its hook DLL never needed (#2409).
      const noHookDll = await hookDllRefusal();
      if (noHookDll) return stopWith(noHookDll);

      // The OBS and disk checks; false when one stopped the batch.
      const obsAndDiskReady = async () => {
        // OBS mode: verify live, right before committing to a batch, rather
        // than trusting whatever a check found minutes (or a whole session)
        // ago — OBS may not have even been open the last time anything
        // checked. This is the actual connectivity check now; see
        // runObsConnectionTest's own doc comment for why it isn't run
        // proactively at app startup instead. If it's not reachable, launch
        // it (much like HLAE doesn't need to already be open either) and wait
        // for it to come up before giving up.
        if (document.querySelector('#config-capture-mode')?.value === 'obs') {
          precheck.step('obs');
          await runObsConnectionTest({ setUp: false });
          if (!isObsConnected() && !(await launchObsAndRetry())) {
            stopWith(STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING);
            return false;
          }
        }

        // Hard safety gate — recomputed fresh on every click regardless of the
        // button's current disabled state, so a stale/unrefreshed guard can
        // never let a capture start without sufficient disk space (this is
        // also what closes the old zero-drive bypass: `availableBytes === 0`
        // now blocks unconditionally instead of skipping the check).
        precheck.step('disk');
        const guard = await refreshLaunchGuard(state);
        if (guard && guard.blocked) {
          // Ahead of the disk branches, and well ahead of the running-game check
          // below: "you haven't picked anything yet" is the answer the user needs,
          // and it should not arrive behind a modal about closing their game.
          if (guard.noHighlightsSelected) {
            stopWith(STRINGS.CAPTURE.NO_HIGHLIGHTS_SELECTED_WARNING);
          } else if (guard.bannedCount > 0) {
            // These two grey Start out, but a batch Studio starts itself gets here.
            stopWith(STRINGS.CAPTURE.bannedCommandsWarning(guard.bannedCount));
          } else if (guard.pathsMissing) {
            stopWith(STRINGS.CAPTURE.PATHS_MISSING_WARNING);
          } else if (guard.agrFpsMissing) {
            stopWith(STRINGS.CAPTURE.AGR_FPS_REQUIRED_WARNING);
          } else if (guard.windowsDriveShort) {
            stopWith(guard.windowsDriveShort);
          } else if (guard.availableBytes === 0) {
            stopWith(STRINGS.CAPTURE.NO_CAPTURE_OUTPUT_DIR_WITH_SPACE);
          } else {
            stopWith(STRINGS.CAPTURE.insufficientDiskSpaceToast(gigabytes(guard.requiredBytes), gigabytes(guard.availableBytes)));
          }
          return false;
        }
        return true;
      };
      if (!(await obsAndDiskReady())) return;

      // A demo may have moved since the queue was loaded (#21). main.js looks
      // for it the same way Load Project does and offers the match; a demo
      // still missing after that stops the batch, since its highlights
      // cannot be captured. A picked demo with more than one map goes ahead
      // on its first map (#217).
      precheck.step('demos');
      const files = () => (state.currentScannedDemos || []).map((d) => d.path).join('\n');
      const filesBefore = files();
      const demosReady = pickedDemosPresent
        ? await pickedDemosPresent({ onProgress: (p) => precheck.step('demos', p?.done, p?.total) })
        : true;
      if (demosReady !== true) {
        if (demosReady === false) stopWith(isOneAlone() ? STRINGS.CAPTURE.DEMO_OF_ONE_MISSING : STRINGS.CAPTURE.DEMOS_MISSING_NOT_STARTED);
        return;
      }
      // Copying demos from Google Drive takes minutes and fills a drive (#1993).
      if (files() !== filesBefore && !(await obsAndDiskReady())) return;
      readQueueAgain();

      precheck.step('maps');
      // A demo damaged before its map starts never loads, and the batch would
      // wait minutes on it: it is left out and named (#2228).
      const tickedOf = (s) => (s.currentScannedDemos || []).filter((d) => (d.streaks || []).some(isPicked));
      const ticked = tickedOf(state);
      if (!ticked.length) return stopWith(STRINGS.CAPTURE.NO_HIGHLIGHTS_SELECTED_WARNING);
      const asked = noteAsked(ticked);
      let picked = leaveOutDemosWithNoMap(ticked);
      if (!picked.length) return stopWith(STRINGS.NO_MAP_DEMOS.NOT_STARTED);
      let pickedPaths = picked.map((d) => d.path);
      // A map a session crashed on before, for a reason the demo file can't
      // show (#207): ask before patching.
      if (!(await confirmCrashMaps(pickedPaths))) return;
      // A demo over the game's entity limit needs no ask: the batch plays
      // a trimmed copy of it (#207, trimmed_demos.rs). One with no camera
      // data captures a frozen view (#920).
      if (!(await confirmNoCameraData(picked))) return;
      // Cut off before its end: plays up to the cut; Repair first swaps the
      // repaired copies into the queue, and a batch that would leave picked
      // highlights out is not started (#1983).
      // Cancel Batch stops it while it repairs (cancelCutOffRepairs); a row's Repair & Split it waited on stops it too.
      const onRepair = (done, total) => { precheck.step('repair', done, total); if (cancelBtn) cancelBtn.disabled = false; };
      const cut = await confirmCutOffDemos(pickedPaths, { demos: picked, onRepair });
      if (cancelBtn) cancelBtn.disabled = true;
      const cutStop = cutOffStopLine(cut, false);
      if (cutStop) return precheck.stop(cutStop);
      if (!cut.go) return;
      readQueueAgain();
      if (cut.tried || picked.some((demo) => !state.currentScannedDemos?.includes(demo))) {
        const lost = cut.tried ? picksLostByRepair(picked, state.currentScannedDemos, cut.repaired) : [];
        if (lost.length > 0) {
          const line = STRINGS.REPAIR.cutOffPicksLost(lost);
          logFrontendEvent(STRINGS.REPAIR.cutOffPicksLostLog(false, line));
          stopWith(line);
          return;
        }
        const { tickedNow, since } = askedAbout(tickedOf(state), asked, state.currentScannedDemos);
        if (!tickedNow.length) return stopWith(since ?? STRINGS.CAPTURE.NO_HIGHLIGHTS_SELECTED_WARNING);
        if (since) showToast(since, 'warning');
        picked = leaveOutDemosWithNoMap(tickedNow, { named: ticked });
        if (!picked.length) return stopWith(STRINGS.NO_MAP_DEMOS.NOT_STARTED);
        pickedPaths = picked.map((d) => d.path);
      }

      precheck.step('paths');
      const activePayload = buildCapturePayload(state, picked);
      if (!activePayload) return; // buildCapturePayload already toasted the reason
      // Why nothing is left to capture, or null: looked at again after each wait.
      const nothingLeft = () => leaveOutTakenBack(activePayload, state, getState?.());
      const noneLeft = nothingLeft();
      if (noneLeft) return stopWith(noneLeft);

      try {
        await validatePaths(activePayload.hlae_path, activePayload.game_path);
      } catch (err) {
        await showBrokenPath(String(err), activePayload.hlae_path);
        precheck.stop(String(err));
        return;
      }
      // A map missing a WAD file stops the game as it loads (#1592).
      if (!(await confirmMissingWads(pickedPaths, activePayload.game_path))) return precheck.stop(STRINGS.CAPTURE_PRECHECK.MAP_WADS);

      // Day of Defeat allows one instance, and the batch does not find that out
      // until after it has patched every demo in the queue — the engine's own
      // "Only one instance of this game can be run at a time" box appears at
      // the end of all that work, with nothing captured. The preview and
      // standalone launches are guarded against this the same way.
      //
      // One started with other launch settings gets its own ask first, naming
      // what differs (#666).
      const launchRequest = {
        hlae_path: activePayload.hlae_path,
        game_path: activePayload.game_path,
        goldsrc_hooks_dll_path: activePayload.goldsrc_hooks_dll_path,
        resolution_width: activePayload.resolution_width,
        resolution_height: activePayload.resolution_height,
      };
      precheck.step('game');
      if (!(await closeGameWithOtherSettings(launchRequest, { button: startBtn }))) {
        precheck.stop(STRINGS.RUNNING_GAME.BATCH_NOT_STARTED_STATUS);
        return;
      }
      let engineAlreadyRunning = false;
      try {
        engineAlreadyRunning = await checkEngineProcesses();
      } catch {
        // Already toasted by ipc_bridge.js — fail open rather than blocking a
        // legitimate batch because the detector itself errored.
      }

      const runBatch = () => {
        const why = nothingLeft();
        if (why) return stopWith(why);
        precheck.handOver();
        showToast(STRINGS.CAPTURE.INITIALIZING_CAPTURE_BATCH, "info");
        startBtn.disabled = true;
        if (cancelBtn) cancelBtn.disabled = false;
        return startBatchWithPayload(activePayload, state);
      };
      // A game plays one version of each map (#1547): map_build_confirm.js.
      const mapVersionsStop = () => precheck.stop(STRINGS.CAPTURE_PRECHECK.MAP_VERSIONS);
      const pathsLeft = () => [...new Set(activePayload.streaks.map((streak) => streak.source_demo))];
      const runInFreshGame = async () => {
        const why = nothingLeft();
        if (why) return stopWith(why);
        return (await confirmMixedMapBuilds(pathsLeft(), activePayload.game_path)) ? runBatch() : mapVersionsStop();
      };

      if (engineAlreadyRunning) {
        // A batch that seeks runs in an open game Studio started with the
        // same hook DLL, instead of asking to relaunch it (#725).
        const reusePid = await runningGameForBatch(launchRequest, activePayload.capture_mode);
        if (reusePid) {
          const why = nothingLeft();
          if (why) return stopWith(why);
          if (!(await confirmOpenGameMapBuilds(pathsLeft(), activePayload.game_path))) return mapVersionsStop();
          showToast(STRINGS.CAPTURE.BATCH_IN_OPEN_GAME_TOAST, "info");
          activePayload.reuse_game_pid = reusePid;
          runBatch();
          return;
        }
        // Its window asks what to do and starts the batch itself; Start comes
        // back behind it in case the answer is no.
        precheck.stop(STRINGS.CAPTURE_PRECHECK.GAME_OPEN);
        requestProcessGuardedLaunch(runInFreshGame, { forBatch: true, button: startBtn });
        return;
      }

      // Before any patching: without Steam the game can't start.
      precheck.step('steam');
      if (!(await ensureSteamReady())) {
        precheck.stop(STRINGS.STEAM.BATCH_NOT_STARTED_STATUS);
        return;
      }
      await runInFreshGame();
    };
  }

  // Split out of the click handler so the process-conflict modal can park it
  // and run it later unchanged.
  function startBatchWithPayload(activePayload, state) {
    keepRenderSettings(activePayload.session_id);
    // A new project's first save can come while the checks run; another project's queue is not this batch's.
    if (getState && isSameProject(state, getState())) activePayload.project_path = getState().projectPath || activePayload.project_path;
    return startCaptureBatch(dispatches.sent(activePayload))
        // No "queued" toast: this resolves before the backend has built the
        // queue, which can still refuse the batch a moment later (#1097). The
        // footer shows the batch from its first capture_status.
        .then(() => {
          setBatchRunning(true);
          warnUnsupportedEngineBuild();
        })
        .catch((err) => {
          console.error("IPC Execution Error (start_capture_batch):", err);
          showToast(STRINGS.CAPTURE.startBatchError(err), "error");
          // Refused as another batch runs: Cancel and the close question are that one's.
          if (captureProgress.isRunning()) return;
          batchCancel.over();
          if (cancelBtn) cancelBtn.disabled = true;
          capturingInFlight = false;
          // The batch never started, so the reminder must not be left standing.
          setBatchRunning(false);
          refreshLaunchGuard(state);
        });
  }

  if (cancelBtn) {
    cancelBtn.addEventListener('click', () => {
      // Before the batch, it stops Repair first (#1983).
      if (cancelCutOffRepairs()) { cancelBtn.disabled = true; return; }
      showToast(STRINGS.CAPTURE.CANCELLING_BATCH_TOAST, "info");
      cancelBtn.disabled = true;
      batchCancel.ask();
      cancelCaptureBatch()
        .then(() => {
          capturingInFlight = false;
          refreshLaunchGuard();
        })
        .catch((err) => {
          console.error("IPC Execution Error (cancel_capture_batch):", err);
          cancelFailed();
        });
    });
  }
}
