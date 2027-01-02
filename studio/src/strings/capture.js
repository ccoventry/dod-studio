// strings/capture.js: the app's text for running a capture batch: the footer, progress and what a batch leaves behind.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';
import { FINISH_NEEDS_STRINGS } from './finish_needs.js';

/** The no-map leave-out names at most this many demos, then counts the rest. */
const NO_MAP_NAMES_MAX = 5;

/** Why clips of a batch from before Studio closed were not looked for, and when they will be. */
const clipsOutOfReach = (n, folders) => `${plural(folders.length, 'the folder', 'the folders')} ${folders.join(', ')} can't be reached. `
  + `Studio checks ${plural(n, 'it', 'them')} the next time it starts with the drive connected.`;
/** "drive E: comes back", by the letters `folders` start with; no letter is named when one has none (a network folder). */
const drivesComeBack = (folders) => {
  const letters = [...new Set(folders.map((folder) => /^[a-z]:/i.exec(folder)?.[0].toUpperCase()))];
  if (!letters.length || !letters.every(Boolean)) return 'the drive comes back';
  const [last, ...others] = [...letters].reverse();
  return plural(letters.length, `drive ${last} comes back`, `drives ${others.reverse().join(', ')} and ${last} come back`);
};
const clipsOfBatches = (n, batches) => `${counted(n, 'clip', 'clips')} of ${plural(batches, 'a capture batch', `${batches} capture batches`)}`;

export const CAPTURE_STRINGS = {
  CAPTURE: {
    andNMore: (n) => `...and ${n} more`,
    AGR_FPS_REQUIRED_WARNING: 'AGR FPS is empty: set it on Configuration → Output Format (marked in red) before starting an AGR capture.',
    PATHS_MISSING_WARNING: 'Set hl.exe and hlae.exe on Configuration → Paths (marked in red) before starting a capture.',
    NO_HIGHLIGHTS_SELECTED_WARNING: 'No highlights selected — tick at least one in Highlight Details on the Highlights tab before starting a capture.',
    droppedBeforeStartLog: (dropped, left) => `${counted(dropped, 'highlight', 'highlights')} unticked, marked Skip or taken out while Studio got the batch ready ${plural(dropped, 'is', 'are')} left out, ${left} ${plural(left, 'is', 'are')} captured.`,
    tickedSinceAsked: (demos) => `Not captured: ${counted(demos, 'demo', 'demos')} ticked while DoD Studio was getting the batch ready. Start another batch for ${plural(demos, 'it', 'them')}.`,
    CLIP_TAKEN_BACK: 'Capture not started: what it was to capture was marked Skip or taken out of the project.',
    DEMO_OF_ONE_MISSING: "Capture not started: this clip's demo is missing. Use its row's Locate… button in Demos.",
    DEMOS_MISSING_NOT_STARTED: "Capture not started: a demo with picked highlights is missing. Use its row's Locate… button, or untick its highlights.",
    NO_DRIVES_CONFIGURED_WARNING: 'No Capture Output folder yet: add one on Configuration → Destinations before starting a capture.',
    OBS_NOT_CONNECTED_WARNING: 'Not connected to OBS — capture mode is OBS, but the last connection check failed. Fix the connection in Configuration → Output Format before starting a capture.',
    bannedCommandsWarning: (n) => `${n} command${n === 1 ? '' : 's'} in Initial or Scheduled Commands can't be used — fix or remove ${n === 1 ? 'it' : 'them'} in the Commands tab before starting a capture.`,
    // Measured 2026-08-28, see docs/direct_to_video_capture.md. Spelled out
    // because both halves report success and the broken output only shows up
    // after rendering — the user has no other way to find out.
    NO_USABLE_OUTPUT_FOLDER_WARNING: 'None of the Capture Output folders can be used: see the red rows in the list.',
    NO_USABLE_SPACE_WARNING: 'None of the configured Capture Output directories have any free space.',
    insufficientSpaceWarning: (required, available) => `Insufficient disk space: capture needs ~${required} GB, only ${available} GB available across the export pool.`,
    insufficientSpaceMakesRoom: (required, available) => `Capture needs ~${required} GB and ${available} GB is free: finished takes will be deleted to make room when the batch starts ("Only when space is needed").`,
    insufficientSpaceRendersMakeRoom: (required, available) => `Capture needs ~${required} GB and ${available} GB is free: the batch will wait between clips for renders to free room ("Render while capturing").`,
    partialProblemsWarning: (unusable) => `${plural(unusable, 'One Capture Output entry', 'Some Capture Output entries')} won't be used (see the red ${plural(unusable, 'row', 'rows')} in the list). Capture will proceed using the rest.`,
    willBeCreatedSingle: (path, doesnt) => `${path} ${doesnt} exist yet — it'll be created when the capture starts.`,
    willBeCreatedMultiple: (doesnt, list) => `These Capture Output entries ${doesnt} exist yet — they'll be created when the capture starts:\n${list}`,
    DOESNT_SINGULAR: "doesn't",
    DOESNT_PLURAL: "don't",
    CAPTURING_ELLIPSIS_DEFAULT: 'Capturing...',
    // #643: the batch's time left, after the status line.
    timeLeftMinutes: (minutes) => ` · about ${minutes} min left`,
    TIME_LEFT_UNDER_A_MINUTE: ' · under a minute left',
    captureErrorToast: (status) => `Capture error: ${status}`,
    CAPTURE_ERROR_STATUS_DEFAULT: 'Unknown error',
    captureErrorStatusText: (status) => `Error: ${status}`,
    CAPTURE_ERROR_TEXT_DEFAULT: 'Capture failed',
    CANCELLED: 'Cancelled',
    BATCH_CANCELLED_TOAST: 'Batch capture cancelled.',
    // Render While Capturing stopped the batch for lack of room: nobody pressed
    // Cancel (#1685). Its toast is RENDER_WHILE_CAPTURING.stoppedToast.
    STOPPED_FOR_ROOM: 'Stopped: no room',
    // The user had the batch stop after a clip (the new look's Clips page).
    STOPPED_AFTER_CLIP: 'Stopped after a clip',
    BATCH_STOPPED_AFTER_CLIP_TOAST: 'Batch capture stopped after a clip, as you asked. The rest were not started.',
    BATCH_COMPLETED_TOAST: 'Batch capture completed successfully!',
    // A batch that ran to its end but left clips uncaptured, or short (#1401).
    batchFinishedWithFailures: (failed, total) => `Batch capture finished, but ${failed} of ${total} clip${total === 1 ? '' : 's'} failed: not marked Captured. See Last Batch and the activity log.`,
    batchFinishedShort: (short, total) => `Batch capture finished: ${short} of ${total} clip${total === 1 ? ' is' : 's are'} shorter than planned. Check ${short === 1 ? 'it' : 'them'} before using ${short === 1 ? 'it' : 'them'}.`,
    // The highlights of the clips the game reported as failed or short (#1401).
    clipsFailed: (labels, more) => `Failed in the game (no usable video), not marked Captured: ${labels.join('; ')}${more > 0 ? ` and ${more} more` : ''}.`,
    // The highlights of the direct-to-video clips with no video (#2082).
    clipsNoVideo: (labels, more) => `No video captured, HLAE's FFmpeg never started: check the FFmpeg path in HLAE's ffmpeg.ini (the HLAE FFmpeg row on Configuration's Paths tab). Not marked Captured: ${labels.join('; ')}${more > 0 ? ` and ${more} more` : ''}.`,
    // The highlights of the clips captured at another picture size than asked for.
    clipsWrongSize: ({ asked, got }, labels, more) => `Came out at ${got.join('x')} instead of ${asked.join('x')}, not marked Captured: ${labels.join('; ')}${more > 0 ? ` and ${more} more` : ''}.`,
    clipsShort: (labels, more) => `Shorter than planned or missing a kill, marked Captured, check before using: ${labels.join('; ')}${more > 0 ? ` and ${more} more` : ''}.`,
    // A clip the batch's end cut short (#1081) left a partial take: it isn't
    // missing. `cutBy` says what ended it: Cancel, the game closing, or an error.
    // A take whose video stopped early (#1105) is partial too: not missing either.
    // Nor is a clip the batch ended before reaching (#1434): `endedBy` says why.
    // The counts are takes_shortfall_toast.js's `takeShortfall`.
    takesFoundMissing: (captured, total, { missing = 0, cutShort = 0, cutBy, stoppedEarly = 0, startedLate = 0, obsSalvaged = 0, failed = 0, noVideo = 0, wrongSize = 0, notReached = 0, endedBy } = {}) => {
      const cutWhen = { game_closed: 'when the game closed', stopped: 'when the batch stopped', room: 'when the batch stopped for lack of room', after_clip: 'when the batch stopped after a clip', studio_closed: 'when DoD Studio closed' }[cutBy] || 'by Cancel';
      const endedWhy = { game_closed: 'the game closed', stopped: 'the batch stopped', room: 'the batch stopped for lack of room', after_clip: 'the batch was stopped after a clip', studio_closed: 'DoD Studio closed' }[endedBy] || 'batch cancelled';
      const parts = [];
      if (missing > 0) parts.push(`${missing} missing`);
      if (notReached > 0) parts.push(`${notReached} not reached (${endedWhy})`);
      if (cutShort > 0) parts.push(`${cutShort} cut short ${cutWhen} (partial take, not captured)`);
      if (stoppedEarly > 0) parts.push(`${stoppedEarly} with video that stops early (partial take, not captured)`);
      // OBS started recording after the clip's first frame (#1109).
      if (startedLate > 0) parts.push(`${startedLate} OBS started recording late (missing the clip's opening, not captured)`);
      // OBS's stop failed and the take was salvaged (#2066).
      if (obsSalvaged > 0) parts.push(`${obsSalvaged} where OBS's stop failed at the clip's end (may be cut off, not captured)`);
      // The game recorded no start, no stop or no frames (#1401).
      if (failed > 0) parts.push(`${failed} failed in the game (not captured)`);
      // A direct-to-video take whose FFmpeg never started (#2082).
      if (noVideo > 0) parts.push(`${noVideo} with no video, HLAE's FFmpeg never started: check HLAE's ffmpeg.ini path (not captured)`);
      if (wrongSize > 0) parts.push(`${wrongSize} at another picture size than asked for (not captured)`);
      return `${captured}/${counted(total, 'take', 'takes')} found on disk — ${parts.join(', ')}.`;
    },
    takesRenderStudioMiss: (captured, total, missingRender) => `${captured}/${counted(total, 'take', 'takes')} captured, but ${missingRender} won't be seen by Render Studio.`,
    allTakesVerified: (total) => `${plural(total, '1 take', `All ${total} takes`)} verified on disk.`,
    highlightsMarkedCaptured: (n) => ` ${counted(n, 'highlight', 'highlights')} marked Captured.`,
    BOTH_PATHS_REQUIRED: 'Set hl.exe and hlae.exe on Configuration → Paths first.',
    NO_CAPTURE_OUTPUT_DIR: 'Add a Capture Output folder on Configuration → Destinations first.',
    NO_CAPTURE_OUTPUT_DIR_WITH_SPACE: 'Configure at least one Capture Output directory with free space before starting a capture.',
    insufficientDiskSpaceToast: (required, available) => `Insufficient disk space. Required: ${required} GB, Available: ${available} GB`,
    INITIALIZING_CAPTURE_BATCH: 'Initializing capture batch...',
    BATCH_IN_OPEN_GAME_TOAST: 'Running the batch in the game that is already open. It stays open afterwards.',
    // A batch that can't jump to its clips; `why` is the backend's
    // (seek_route.rs, hook_batch.rs).
    patchedInstead: (why) => `This batch can't jump to its clips: ${why}. It plays patched copies of your demos instead, which takes longer.`,
    // On the message that hl.exe or HLAE isn't at its path (broken_path.js).
    OPEN_BROKEN_PATH: 'Open the setting',
    startBatchError: (err) => `Error starting batch: ${err}`,
    CANCELLING_BATCH_TOAST: 'Cancelling batch...',
    EMPTY_DASH: '—',
  },
  // ── Closing Studio while a capture batch runs (batch_close_prompt.js, #545) ──
  BATCH_CLOSE_MODAL: {
    TITLE: 'Capture batch running',
    MESSAGE: 'A capture batch is still running. If you close DoD Studio, the game keeps capturing on its own, and Studio checks the takes and marks them Captured the next time it opens. Cancelling the batch keeps the clips already captured and cuts short the clip being captured now.',
    CLOSE_BUTTON: 'Close, keep capturing',
    KEEP_OPEN_BUTTON: 'Keep Studio open',
    // An OBS batch can't run without Studio, which starts and stops OBS for
    // each clip (#1981): its close only cancels.
    OBS_MESSAGE: 'A capture batch is still running in OBS mode, where Studio starts and stops each recording, so the batch can\'t go on without it. Closing DoD Studio cancels the batch and closes the game. The clips already captured are kept, and the clip being captured now is cut short.',
    CANCEL_RUNNING_AND_CLOSE_LOG: 'Closing DoD Studio: cancelling the running capture batch first',
    WAITING_FOR_CANCEL_LOG: 'Closing DoD Studio: waiting for the cancelled capture batch to end first',
    // The batch's start has not reached the game yet (#545): Studio waits for
    // it before asking, so the game does not sit at its main menu.
    WAIT_TITLE: 'Closing DoD Studio',
    starting: (secondsLeft) => `The game is still starting. Studio is starting the batch in it first, so it can keep capturing after Studio closes… (up to ${secondsLeft} s)`,
    NOT_STARTED_TITLE: 'Capture batch not started',
    NOT_STARTED_MESSAGE: 'The batch has not started in the game yet, so the game cannot capture it on its own. Closing DoD Studio cancels the batch and closes the game.',
    CANCEL_AND_CLOSE_BUTTON: 'Cancel batch and close',
    CANCELLING: 'Cancelling the batch and closing the game…',
    // The cancel was refused, or the batch was still running after the wait
    // (#1835): Studio stays open, and closing it again quits anyway.
    cancelFailed: (err) => `Could not cancel the capture batch (${err}), so DoD Studio stays open. Close it again to quit anyway; the batch may keep running.`,
    cancelTimedOut: (seconds) => `A capture batch is still running ${seconds} s after the cancel, so DoD Studio stays open. Close it again to quit anyway; the batch may keep running.`,
    // The same for an OBS batch: only Studio stops OBS's recording, so it
    // may go on after Studio quits (#1981).
    cancelFailedObs: (err) => `Could not cancel the capture batch (${err}), so DoD Studio stays open. Close it again to quit anyway; OBS may still be recording: stop it in OBS if it is.`,
    cancelTimedOutObs: (seconds) => `A capture batch is still running ${seconds} s after the cancel, so DoD Studio stays open. Close it again to quit anyway; OBS may still be recording: stop it in OBS if it is.`,
    cancelFailedLog: (err) => `Closing DoD Studio: cancelling the batch failed (${err}); Studio stays open and the next close quits`,
    cancelTimedOutLog: (seconds) => `Closing DoD Studio: a capture batch was still running ${seconds} s after the cancel; Studio stays open and the next close quits`,
    CLOSED_AFTER_FAILED_CANCEL_LOG: 'Closing DoD Studio with the batch still running: closed again after its cancel did not stop it',
  },
  // ── What a running batch holds back (batch_guard.js, #1085) ──
  BATCH_GUARD: {
    HELD_TITLE: 'A capture batch is running. Wait for it to finish, or cancel it.',
    REFUSED_TOAST: 'A capture batch is running: this project stays open until it ends.',
  },
  // ── A batch that ran while Studio was closed (batch_catch_up.js, #545) ──
  BATCH_CATCH_UP: {
    caughtUp: (captured, total, marked, rendered = 0) => `A capture batch ran while DoD Studio was closed: ${captured} of ${counted(total, 'clip', 'clips')} ${plural(captured, 'is', 'are')} on disk.`
      + (marked > rendered ? ` ${counted(marked - rendered, 'highlight', 'highlights')} marked Captured.` : '')
      + (rendered > 0 ? ` ${counted(rendered, 'highlight', 'highlights')} marked Rendered: ${plural(rendered, 'its clip was', 'their clips were')} finished before it closed.` : ''),
    // Its direct-to-video clips with no video (#2082), not marked Captured.
    noVideo: (n) => ` ${n} captured no video: HLAE's FFmpeg never started, check the FFmpeg path in HLAE's ffmpeg.ini (the HLAE FFmpeg row on Configuration's Paths tab).`,
    // Its takes with video that stops early (#1105), not marked Captured.
    stoppedEarly: (n) => ` ${n} not marked Captured: ${plural(n, 'its', 'their')} video stops early (partial ${plural(n, 'take', 'takes')}).`,
    // Its clips a batch would have rendered with Studio open (catch_up_renders.js),
    // or for `copy` only copied: OBS clips kept as captured already are videos.
    toRender: (n, copy) => (copy
      ? ` ${counted(n, "clip isn't", "clips aren't")} copied to an export folder yet: ${FINISH_NEEDS_STRINGS.FINISH_NEEDS.COPY_BY_HAND}.`
      : ` ${counted(n, 'clip still needs', 'clips still need')} rendering: ${FINISH_NEEDS_STRINGS.FINISH_NEEDS.RENDER_BY_HAND}.`),
    // Its clips of another picture size than asked for, not marked Captured.
    wrongSize: (n) => ` ${n} not marked Captured: the game captured another picture size than Width and Height ask for.`,
    // Its OBS takes salvaged after OBS's stop failed (#2066), not marked Captured.
    obsSalvaged: (n) => ` ${n} not marked Captured: OBS's stop failed at the clip's end, so the take may be cut off.`,
    // Its OBS takes whose dodstudio_obs_take.json can't be read, not marked Captured.
    obsStateUnreadable: (n) => ` ${n} not marked Captured: ${plural(n, 'its OBS note', 'their OBS notes')} can't be read, so ${plural(n, 'the take', 'the takes')} may be cut off.`,
    // Its clips left for a later start, as their drive or the project's isn't there.
    // One message for all of them, whatever their batches; each batch's own says only that some wait.
    notChecked: (n, batches, folders) => `${clipsOfBatches(n, batches)} that ran while DoD Studio was closed could not be checked: ${clipsOutOfReach(n, folders)}`,
    someNotChecked: (n) => ` ${n} more could not be checked.`,
    OTHERS_CHECKED: ' Its other clips were checked at an earlier start.',
    // Giving up those clips, from that message (catch_up_forget.js).
    LOOKING_AGAIN: 'Looking whether the drive is connected now…',
    // Then each batch's own message says what was found.
    driveBack: (n) => `The drive is connected again, so DoD Studio checked ${plural(n, 'the clip', `${n} clips`)} instead of forgetting ${plural(n, 'it', 'them')}.`,
    forgetButton: (n) => `Forget ${plural(n, 'this clip', 'these clips')}`,
    forgetTitle: (n) => `Forget ${counted(n, 'clip', 'clips')}?`,
    forgetMessage: (n, batches, folders) => `${clipsOfBatches(n, batches)} ${plural(n, 'waits', 'wait')} for ${plural(folders.length, 'the folder', 'the folders')} ${folders.join(', ')}. `
      + `DoD Studio stops waiting for ${plural(n, 'it', 'them')}, and stops saying so at each start. No video is deleted.\n\n`
      + `This can't be undone: if ${drivesComeBack(folders)}, DoD Studio does not check ${plural(n, 'this clip', 'these clips')} and does not mark ${plural(n, 'its', 'their')} highlights Captured. You would look at ${plural(n, 'it', 'them')} and set the highlights' Status yourself.`,
    forgotten: (n) => `Forgot ${counted(n, 'clip', 'clips')}: DoD Studio won't look for ${plural(n, 'it', 'them')} again. No video was deleted.`,
    FORGET_NONE_LEFT: 'Nothing to forget: DoD Studio no longer waits for these clips, or another window of it is checking them now.',
    notForgotten: (n, err) => `${counted(n, 'clip was', 'clips were')} not forgotten: ${err}`,
    NOTHING_TO_MARK: 'Nothing was marked: none of its highlights are in the open queue, or they are already marked.',
    nothingToMarkIn: (name) => `Nothing was marked: none of its highlights are in the project ${name}, or they are already marked.`,
    NOTHING_CAPTURED_LOG: 'Batch catch-up: no clip of the batch was captured, so nothing was marked.',
    NOTHING_TO_MARK_LOG: 'Batch catch-up: no highlight of the batch needed marking in the open queue; the project was left as it was.',
    projectUpdated: (name) => `Marked them in the project ${name}.`,
    SAVED_OPEN_PROJECT: 'Saved them in the open project.',
    savedLog: (name) => `Batch catch-up: saved the open project ${name} with the batch's marks.`,
    notSavedLog: (why) => `Batch catch-up: marked the open project but did not save it (${why}).`,
    NOT_SAVED_NOT_ONLY_CHANGE: 'it had other unsaved changes, or the save failed: see the project line above',
    NO_PROJECT_LOG: 'Batch catch-up: marked the open queue; no project file is open, so nothing was saved.',
    projectNotNotedLog: (err) => `Could not tell the running batch where its project is saved: ${err}`,
    projectNotUpdated: (name, err) => `Could not mark them in the project ${name}: ${err}`,
    checkFailed: (err) => `Could not check the clips of a batch that ran while DoD Studio was closed: ${err}`,
    // A batch Studio watched to its end, whose marks were never saved
    // (batch_marks.rs): the same counts, and why they are made only now.
    marksMade: (marked, rendered = 0) => (marked === 0
      ? 'DoD Studio closed before the project was saved after the last capture batch, so it noted the clips that the batch captured again.'
      : `DoD Studio closed before the project was saved after the last capture batch, so it marked what the batch captured again: ${counted(marked, 'highlight', 'highlights')}${rendered > 0 ? `, ${rendered} of them Rendered` : ''}.`),
    marksNotMade: 'DoD Studio closed before the project was saved after the last capture batch, and marking what the batch captured failed.',
    MARKS_ALREADY_THERE_LOG: 'Batch marks: the project already had them.',
    TRIES_AGAIN: 'DoD Studio tries again when you open the project, and at its next start.',
    marksNotNotedLog: (err) => `Could not note that a batch's marks are saved: ${err}`,
    unsavedNotReadLog: (err) => `Could not look for batch marks that were never saved: ${err}`,
    // The game is open, so the batch may still be capturing in it (#20).
    WAITING_FOR_GAME: 'The game may still be capturing a batch from before DoD Studio closed, or from another DoD Studio window. Studio checks its clips and marks them Captured once the game closes.',
    STILL_RUNNING_NOT_STARTED: 'Not started: the game may still be capturing a batch from before DoD Studio closed, or from another DoD Studio window. Wait for the game to close, or close it, and start again.',
  },
  // ── Launch Preview and Review while a batch uses the game (batch_in_game.js) ──
  BATCH_IN_GAME: {
    preview: {
      CAPTURE_RUNNING: 'Not previewed: a capture batch is running, and the preview would take its demo away. Wait for the batch to end.',
      STILL_RUNNING_IN_GAME: 'Not previewed: the game may still be capturing a batch from before DoD Studio closed, or from another DoD Studio window. Wait for the game to close, or close it, and try again.',
    },
    review: {
      CAPTURE_RUNNING: 'Review not started: a capture batch is running, and the review would take its demo away. Wait for the batch to end.',
      STILL_RUNNING_IN_GAME: 'Review not started: the game may still be capturing a batch from before DoD Studio closed, or from another DoD Studio window. Wait for the game to close, or close it, and try again.',
    },
  },
  // ── Clips a batch never got to, offered after catching up (batch_resume.js, #20) ──
  BATCH_RESUME: {
    TITLE: 'Capture the rest?',
    message: (captured, total, left) => (captured === 0
      ? `A capture batch stopped before the end while DoD Studio was closed, and none of its ${total === 1 ? 'clip is' : `${total} clips are`} on disk.`
      : `A capture batch stopped before the end while DoD Studio was closed. ${captured} of ${counted(total, 'clip', 'clips')} ${plural(captured, 'is', 'are')} on disk and marked Captured; ${left === 1 ? '1 clip was' : `${left} clips were`} not captured.`),
    // When only some of the batch's clips could be checked at this start.
    messageForSome: (captured, total, left) => `${counted(total, 'clip', 'clips')} of a capture batch that ran while DoD Studio was closed ${plural(total, 'was', 'were')} checked now: ${captured} on disk and marked Captured, ${left} not captured.`,
    inProject: (name) => `Capture them now? Studio opens the project ${name}, ticks just those highlights and starts a capture batch.`,
    // For a clip that was captured alone.
    inProjectAlone: (name) => `Capture it now? Studio opens the project ${name} and captures just that clip. The ticks stay as they are.`,
    IN_QUEUE_ALONE: 'Capture it now? Studio captures just that clip. The ticks stay as they are.',
    IN_QUEUE: 'Capture them now? Studio ticks just those highlights and starts a capture batch.',
    CAPTURE_BUTTON: 'Capture them now',
    CAPTURE_ONE_BUTTON: 'Capture it now',
    NOT_NOW_BUTTON: 'Not now',
    ASKS_AGAIN: 'A capture batch is running: DoD Studio asks again once it has ended.',
    NONE_FOUND: 'Could not find those highlights in the project, so no batch was started.',
    someLeftOut: (out, total) => `${out} of the ${total} highlights ${plural(out, 'is', 'are')} left out: marked Skip or no longer in the project.`,
    ALL_SKIPPED: 'What is left to capture is marked Skip, so no batch was started.',
  },
  // ── Highlights unticked once a batch has captured them (batch_untick.js) ──
  BATCH_UNTICK: {
    logLine: (unticked, shortLeft) => `Capture batch ended: unticked ${unticked} captured ${plural(unticked, 'highlight', 'highlights')}, left ${shortLeft} short ${plural(shortLeft, 'one', 'ones')} ticked.`,
    // For a batch that ended while Studio was closed, in its project's file.
    fileLogLine: (name, unticked, shortLeft) => `Batch catch-up: unticked ${unticked} captured ${plural(unticked, 'highlight', 'highlights')} in the project file ${name}, left ${shortLeft} short ${plural(shortLeft, 'one', 'ones')} ticked.`,
  },
  // #443: the capture summary strip above Start Capture Batch.
  CAPTURE_SUMMARY: {
    MODE_FRAMES: 'Frame sequence',
    modeVideo: (codec) => (codec ? `Video · ${codec}` : 'Video'),
    modeObs: (fps) => `OBS @ ${fps} fps`,
    modeAgr: (fps) => (fps > 0 ? `AGR for Blender @ ${fps} fps` : 'AGR for Blender (AGR FPS not set)'),
    format: (w, h, fps) => `${w}×${h} @ ${fps} fps`,
    commands: (name, edited) => `Commands: ${name}${edited ? ' (edited)' : ''}`,
    COMMANDS_NONE: 'Commands: none',
    scheduled: (n) => (n === 0 ? 'No scheduled commands' : `${n} scheduled command${n === 1 ? '' : 's'}`),
    banned: (n) => `${n} banned command${n === 1 ? '' : 's'}`,
    DECALS_CLEARED: 'Decals cleared',
    DECALS_KEPT: 'Decals kept',
    finish: (codec) => (codec ? `Finish: ${codec}` : 'Finish: on'),
    FINISH_OFF: 'Finish: off',
    FINISH_KEEP: 'Keep as captured',
    NO_DESTINATION: 'No destination folder',
    LINK_TITLE: 'Open this setting in Configuration',
  },
  // ── batch_results.js: the Last Batch panel (#172) ──────────────────────
  BATCH_RESULTS: {
    title: (time) => `Last batch, ended ${time}`,
    titleChecked: (time) => `Last batch, checked ${time}`,
    DISMISS: 'Hide until the next batch',
    outcome: (kind, text) => ({
      completed: 'Completed.',
      cancelled: 'Cancelled.',
      room_stop: 'Stopped: no room for the next clip.',
      clip_stop: 'Stopped after a clip.',
      unwatched: 'Ran while Studio was closed.',
      error: /[.!?]$/.test(text) ? `Stopped: ${text}` : `Stopped: ${text || 'see the activity log'}.`,
    })[kind] || '',
    totals: (captured, takes, size, notRenderable) => `${captured} of ${takes} take${takes === 1 ? '' : 's'} on disk, ${size}${notRenderable > 0 ? `; ${notRenderable} Render Studio can't use yet` : ''}.`,
    // `why` is the one the message at the batch's start gave (CAPTURE.patchedInstead).
    patched: (why) => `This batch used patched copies of your demos, because it couldn't jump to its clips: ${why}.`,
    CHECKING: 'Checking the takes on disk…',
    kills: (n) => `${n} kill${n === 1 ? '' : 's'}`,
    merged: (n) => `(+${n} more, captured as one take)`,
    // A take that recorded its long gaps between kills sped up (#831).
    rampedGaps: (n, speed) => `(${n === 1 ? 'gap' : `${n} gaps`} at ${speed}x)`,
    STATUS: {
      ok: 'Captured',
      // Rendered, then its take deleted by Studio: Render While Capturing
      // (#2111), take cleanup or Delete Take (#2272).
      rendered: 'Captured and rendered',
      // Studio deleted the take before its clip rendered (Delete Take, #2272).
      deleted: 'Captured, take deleted since',
      unrenderable: "Captured, can't render yet",
      missing: 'Missing',
      cut_short: 'Cut short by Cancel (partial take, not captured)',
      short: 'Video stops early (partial take, not captured)',
      // What the game reported about the clip (#1401).
      failed: 'Failed in the game: no usable video (not captured)',
      late: 'OBS started late (missing the opening, not captured)',
      // An OBS take salvaged after OBS's stop failed (#2066).
      obs_salvaged: "OBS's stop failed at the clip's end: may be cut off (partial take, not captured)",
      // An OBS take whose dodstudio_obs_take.json can't be read.
      obs_state_unreadable: "Its OBS note can't be read, so it may be cut off (partial take, not captured)",
      // A direct-to-video take with sound and no video (#2082).
      no_video: "No video: HLAE's FFmpeg never started, check HLAE's ffmpeg.ini path (not captured)",
    },
    // A clip the batch's end cut short, by what ended it (#1081).
    cutShortBy: (cutBy) => ({
      game_closed: 'Cut short: the game closed (partial take, not captured)',
      stopped: 'Cut short: the batch stopped (partial take, not captured)',
      room: 'Cut short: the batch stopped for lack of room (partial take, not captured)',
      after_clip: 'Cut short: the batch stopped after a clip (partial take, not captured)',
      // An OBS recording nobody stopped: Studio closed mid-clip (#20).
      studio_closed: 'Cut short: DoD Studio closed while OBS recorded it (not captured)',
    })[cutBy] || 'Cut short by Cancel (partial take, not captured)',
    // A clip the batch ended before reaching (#1434), by what ended it.
    notReachedBy: (endedBy) => ({
      game_closed: 'Not reached: the game closed first',
      stopped: 'Not reached: the batch stopped first',
      room: 'Not reached: the batch stopped for lack of room first',
      after_clip: 'Not reached: the batch was stopped after an earlier clip',
      studio_closed: 'Not reached: DoD Studio closed first',
    })[endedBy] || 'Not reached: the batch was cancelled first',
    // A clip whose demo the game's batch skipped, with the hook's reason (#2025).
    skippedByGame: (why) => `Not captured: the game skipped this demo: ${why}`,
    // A take of another picture size than asked for.
    wrongSize: ({ asked, got }) => `Came out at ${got.join('x')}, not ${asked.join('x')}${got.join('x') === '640x480' ? ": the game doesn't have that size" : ''} (not captured)`,
    // A take whose video FFmpeg stopped writing mid-clip, against its audio (#1105).
    shortTake: (video, audio) => `Video stops early: ${video.toFixed(1)} s of ${audio.toFixed(1)} s (partial take, not captured)`,
    // Why the game's clip failed (#1401).
    clipFailed: (why) => ({
      no_start: 'Failed: the game never started capturing it (not captured)',
      no_stop: 'Failed: the game never stopped capturing it (not captured)',
      no_frames: 'Failed: the game captured no frames (not captured)',
    })[why] || 'Failed in the game: no usable video (not captured)',
    // A take shorter than its plan, or missing a kill: still captured (#1401).
    clipShort: (recorded, planned, killsOutside) => killsOutside > 0
      ? `Captured, but missing ${killsOutside} kill${killsOutside === 1 ? '' : 's'}: ${recorded.toFixed(2)} s of ${planned.toFixed(2)} s planned`
      : `Captured, but short: ${recorded.toFixed(2)} s of ${planned.toFixed(2)} s planned`,
    // An OBS take recorded across game freezes (#2388): OBS went on
    // recording the still window. `seconds` holds each freeze's length, as
    // the hook's watchdog measured it: up to about a second over (more while
    // it writes a hang's dump), so "about".
    recordedAcrossFreeze: (seconds) => {
      const total = Math.round(seconds.reduce((sum, s) => sum + s, 0));
      const across = seconds.length === 1 ? `a freeze of about ${total} s` : `${counted(seconds.length, 'freeze', 'freezes')}, about ${total} s in all`;
      return `Captured, but across ${across}: the video holds a still picture for that time`;
    },
    // A take OBS started recording after its clip's first frame (#1109).
    startedLate: (ms) => `OBS started ${ms} ms late: missing the clip's opening (not captured)`,
    OPEN_FOLDER: 'Open folder',
    // A partial take's status once Studio deleted it (#2272).
    deletedSince: (status) => `${status}; take deleted since`,
    // The activity log's line when takes Studio deleted change rows (#2272).
    deletedLog: (n) => `Last Batch: marked ${n} take${n === 1 ? '' : 's'} Studio deleted after the batch's take check.`,
    // OBS mode's per-take frame loss (#172).
    obsCell: (skippedPct, missedPct) => `OBS: ${skippedPct}% skipped${missedPct >= 0.1 ? `, ${missedPct}% missed` : ''}`,
    obsCellTitle: (skipped, frames, missed, rendered) => `OBS left out ${skipped} of ${frames} frames because the encoder couldn't keep up, and ${missed} of ${rendered} because it couldn't draw them in time. A few tenths of a percent is normal; past 5% the take looks choppy.`,
    obsSummary: (lagging, clips, fix) => `OBS dropped frames in ${lagging} of ${clips} take${clips === 1 ? '' : 's'}. ${fix}`,
  },
  // ── obs_drop_rate.js: OBS mode's live drop rate (#172) ─────────────────
  OBS_DROP_RATE: {
    line: (clip, skippedPct, missedPct, recording) => `OBS, clip ${clip}${recording ? '' : ' done'}: ${skippedPct}% of frames skipped, ${missedPct}% missed`,
    LINE_TITLE: "Frames OBS left out of this clip so far. Skipped: the encoder couldn't keep up. Missed: OBS couldn't draw them in time. A few tenths of a percent is normal; past 5% the clip looks choppy.",
    lagging: (pct, encoder, fix) => `OBS is dropping ${pct}% of frames (${encoder ? "the encoder can't keep up" : "OBS can't draw them in time"}): the clip will be choppy. ${fix}`,
    LAGGING_TITLE: 'Over the last 5 seconds. Each clip\'s total is in Last Batch when the batch ends.',
    fix: (fps) => (fps > 60
      ? 'Lower OBS Capture FPS to 60 (Configuration → Output Format) and capture again.'
      : 'Lower OBS Capture FPS or the resolution (Configuration → Output Format) and capture again.'),
  },
  // ── no_map_demos.js: damaged demos Start Capture Batch and Review leave out, the
  //    game being unable to load them (#2228)
  NO_MAP_DEMOS: {
    leftOut: (names, from = 'batch') => {
      const shown = names.slice(0, NO_MAP_NAMES_MAX);
      const rest = names.length - shown.length;
      const list = shown.join(', ') + (rest > 0 ? ` and ${rest} more` : '');
      return names.length === 1
        ? `Left out of the ${from}: ${list}. It is damaged before its map starts, so the game can't load it.`
        : `Left out of the ${from}: ${list}. They are damaged before their map starts, so the game can't load them.`;
    },
    // Launch Preview, Watch in Game and Test Capture, on one such demo.
    notPlayed: (name) => `${name} is damaged before its map starts, so the game can't load it.`,
    NOT_STARTED: "Capture not started: every demo with picked highlights is damaged before its map starts, so the game can't load any of them.",
  },
  // ── capture_precheck.js: the Capture footer's line while Start Capture
  //    Batch checks everything before the batch starts (#953)
  CAPTURE_PRECHECK: {
    STARTING: 'Getting ready to capture…',
    OBS: 'Checking OBS…',
    DISK: 'Checking the disk space…',
    DEMOS: 'Checking the picked demos are where they were…',
    demosCounted: (done, total) => `Checking the picked demos are where they were (${done} of ${total})…`,
    MAPS: 'Checking the maps and demos for known problems…',
    // Repair first, before the batch, on demos cut off before their end (#1983)
    // or stopped by a connection stall (#2297).
    repairing: (done, total) => `Repairing demos first (${done} of ${total})…`,
    PATHS: 'Checking the game and HLAE paths…',
    GAME: 'Checking whether the game is already open…',
    STEAM: 'Checking Steam…',
    NOT_STARTED: 'Not started.',
    GAME_OPEN: 'Not started yet: the game is already open.',
    MAP_VERSIONS: 'Not started: some demos would play on another version of their map.',
    MAP_WADS: 'Not started: a map is missing a WAD file the game needs.',
  },
  // ── capture_progress.js: the capture batch's footer line and bar (#952)
  CAPTURE_PROGRESS: {
    // A clip not captured in a batch that ran to its end failed; a short one
    // is captured but shorter than planned (#1401).
    done: (duration, captured, total, short = 0) => {
      if (total == null) return `Done in ${duration}`;
      const clips = total === 1 ? 'clip' : 'clips';
      const head = captured === total
        ? `Done in ${duration}: ${total} ${clips} captured`
        : `Done in ${duration}: ${captured} of ${total} ${clips} captured, ${total - captured} failed`;
      return short > 0 ? `${head}, ${short} shorter than planned` : head;
    },
    startLog: () => '[capture] started',
    // Same wording as the footer: failed only for a batch that ran to its end.
    endLog: (outcome, elapsed, captured, total, short = 0) => {
      const failed = outcome === 'completed' && total != null ? total - captured : 0;
      const counts = total == null ? '' : `: ${captured} of ${counted(total, 'clip', 'clips')} captured`;
      const word = { room_stop: 'stopped for lack of room', clip_stop: 'stopped after a clip' }[outcome] ?? outcome;
      return `[capture] ${word} after ${elapsed}${counts}${failed > 0 ? `, ${failed} failed` : ''}${short > 0 ? `, ${short} shorter than planned` : ''}`;
    },
  },
};
