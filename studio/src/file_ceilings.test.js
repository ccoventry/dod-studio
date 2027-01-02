import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

// A line ceiling per hot frontend file (#1179), beside main_js_budget.test.js
// and the Rust twin source-checks/tests/file_ceilings.rs. A prompt to look, not a
// limit to design around: a file past its number is asking whether it still
// has one job (docs/coding_standards.md, section 1). Move the code that
// belongs to another area into its own module, or raise the number with the
// reason in the PR. Each is the size on the day it was set plus about 3%.
// Ceilings come down as well as up (#2172): one more than about 5% above its
// file's size fails, so a PR that moves code out lowers the number to the new
// size plus 3%. Every file over PROMPT_LINES has one, in subfolders too
// (`strings/`), keyed by its path under src/.
// About 600 lines for JavaScript, as section 1 of the coding standards says
// (Rust's prompt is 1,000; the owner chose 600 here on #1936).
const PROMPT_LINES = 600;
const SRC = path.dirname(fileURLToPath(import.meta.url));
const MAX_ROOM_PERCENT = 5;
const CEILINGS = {
  'capture_pane.js': 1564, // +4: a batch's marks are noted as not saved yet (batch_marks.js); +15: Start looks at the queue again after each wait, the rules in capture_taken_back.js; +4: a line that no longer holds taken back once the game has closed, its logic in capture_precheck.js; +9: the line above Start on a size the game doesn't have, its logic in game_size_check.js; +2: a project first saved while Start's checks run is the one the batch names; +10: a cancelled batch counts as running until its game has closed (isCaptureCancelled, for the close prompt), a refused Start leaves the running batch its controls, and a take marks its highlight where a Split, Repair or rescan moved it, that logic in capture_pane_logic.js; +1: a batch's start keeps its render settings, the logic in batch_render_settings.js; +4: the hook DLL check ahead of every slow step, its import, a comment and the check, its logic in hook_dll_check.js (#2409's review; local_copies.js holds no step of these checks to carry it); +4: the footer's warning names a setting's place as the look that shows does, and a wrong path's message has a button, their logic in place_names.js and broken_path.js (#2462); +5: a batch of the clips the last one left out, for the new look's Clips page (captureJust), what it takes decided in capture_pick.js; +42: a batch of one clip for the new look's Clips page (captureOne, isCaptureBusy, its tick left alone, a batch's report read against its own list), what it takes decided in capture_pick.js, and the two reasons Start is greyed out for said by the checks too, which a batch Studio starts itself reaches; +1: a batch stopped for lack of room raises a Windows notification, its title and text from capture_progress.js's stopToast (#1704); +2: freeze_warning's import and its one startFreezeWarning wiring line, its logic in freeze_warning.js (#2388); +9: the OBS and disk checks as one step, run again when a demo's file changed during the demo check, since copying demos from Google Drive takes minutes and fills a drive (#1993), its logic in local_copies.js; +4: the picked list built the same way before and after Repair first, demos damaged before their map left out both times (#1983, #2228); +6: Cancel Batch stops Repair first while it repairs (three cut-off demos took 33 s), its logic in cut_off_demos.js (#1983); +11: Repair first does not start a batch that would leave picked highlights out (the picked list read again after it, the check and its logged stop line), the check in cut_off_demos.js (#1983); +5: the before-batch offer to repair demos cut off before their end (its import, the call with its repair step, and reading the queue again after a repair), its logic in cut_off_demos.js (#1983); +3: Start Capture Batch leaves out a demo damaged before its map starts: the import of no_map_demos.js's leaveOutDemosWithNoMap, a line more in buildCapturePayload's doc comment for its picked demos, and the leave-out's comment and refusal less the picked list now built once, its logic in no_map_demos.js (#2228); +2: the batch's end and its take check reported to batch_serial, so the close prompt's cancel waits for the marks (#1981's review); +4: Start Capture Batch waits while a Watch in Game or Test Capture starts, its import and check (#2113's review); +1: the progress-only comment names Test Capture beside the OBS capture test (#2113); +2: skipped_demos_line's import and its one startSkippedDemosLine wiring line, its logic in skipped_demos_line.js (#2025); +9: configCheckRequest, the config checks' request shared with the setting values view (#478); +1: the import of batch_serial's bumpBatchSerial for the close prompt (#1835); was 1406 for hl_path_watch's readHlPath (#1630)
  'main.js': 604, // its budget, with the reasons, is main_js_budget.test.js's; here since it passed PROMPT_LINES (#1993)
  'hd_pane.js': 1315, // lowered from 1350 to its size (1277) plus 3% (#2172)
  'render_pane.js': 1203, // +2: Tidy Take Folders' import and its one startTakeTidy wiring line, its logic in take_tidy.js (#1527); +1: the import of render_clear_refusals' toastRenderFailure for the Clear Queue refusal warnings (#1881)
  'overviews_pane.js': 1150,
  'analyzer_report.js': 1172, // +12: the score timeline drawn again at a new width, with the chart it belongs to; +10: the tab buttons' wiring, which Studio and the web analyzer each had, and what the two hand the report (#238)
  'analyzer_browser.js': 868, // lowered from 900 to its size (843) plus 3% (#2172)
  'detail_pane.js': 656, // +3: Launch Preview leaves a game that captures a batch alone, its check in batch_in_game.js; +1: Launch Preview refuses a demo damaged before its map; its size (633) plus 3%: the window about a game already open is guarded_launch.js's, a highlight's card highlight_card.js's (part of #621), and what its boxes do highlight_fields.js's
  // Every frontend call into the backend goes through it, one thin wrapper per
  // command (#2172: its size, 2313, plus 3%).
  'ipc_bridge.js': 2770, // +1: a review goes to the game with its id; +17: batchMarksSaved and unsavedBatchMarks, a batch's marks being in the project's file or still to be made, and a toast when an overview's edits can't be opened; +12: the update's download and install as two calls, so unsaved work is asked about again between them (#2206); +22: checkWaitingClips and forgetWaitingClips, looking again for a batch's clips that wait for a drive and giving them up; +12: reviewHookDllMissing, Review's same early check before it starts the game (#2273); +10: gameSizes, the sizes the screen lists for the game; +11: setBatchProject, the file a running batch's project was saved in; +10: demoAuditorAllowed, whether this build has the Demo Auditor; +11: previewHookDllMissing, Launch Preview's same early check before its Google Drive copy (#2409's review); +11: watchHookDllMissing, Watch in Game's same early check before its Google Drive copy (#2409's review); +11: hookDllMissing, the hook DLL check Start Capture Batch, Test Capture and the OBS test make first (#2409's review); +10: takeOpenedBeside, for a second window to say why it opened (#2080); +20: stopTakingOpenFiles, so a file opened from Explorer while Studio closes opens in a new window, and takeOpenFilesAgain for a close that leaves Studio open (#2080); +11: matchDemosOf, the other demos of a demo's match on this PC (#1584); +11: otherDemoCopies, a demo's other copies on this PC (#1584); +22: lookForNewerHlae and newerHlae, the two calls behind the Setup page's word on a newer HLAE (#1492); +20: the look for highlights after a demo's damage and its cancel, two invoke wrappers with their contract (#2299); +11: reviewLibraryAll, every saved Review mark, for the Likely Keeps percentages (the UI facelift); +7: stopBatchAfterClip, the batch's end between two clips; +11: playVideo, a finished clip in the PC's own player; +11: captureFolderDrives, the drive a capture folder's files land on past a junction, for the Setup window's free-space line (#2056); +11: drainFrontendLog, the close's wait for the activity log's queued lines before the window goes (#2012); +2: the calls that say how a demo's file ends (#1972); +50: the seven calls behind Send to DoD Studio, less the progress listening saveProblemReport now shares with them (#2147); +12: renderFfmpegFound, the look for FFmpeg before a batch's clips are finished (#440); +38: the four calls that find and copy demos on Google Drive (#1993); +1: a scan's game path (#621)
  // Over the 600-line prompt when it came in (#2172), at their size plus 3%.
  'strings/capture_config.js': 1014,
  // Over the prompt once #1866's Find Moved Videos list (its toasts, labels and
  // log lines) met dev's #2302 plural wording: its size (606) plus 3%.
  'strings/render.js': 652, // +3: an update's question about running renders promises no removed file (#2206); +1: why a take whose demo stopped mid-clip is partial; +3: a take longer by a game freeze, and a failed delete's toast that names the scan only for a take off the list; +2: the Codec picker's lines for DNxHR HQ and HuffYUV, which VEGAS 21 can't open; +1: what a HUD's own row with no finding says; +2: takes a scan kept because their drive isn't connected; +1: the Codec picker's tooltip, which says a running batch keeps its own; +5: the texts of #2362, #2535 and #2536 together, each within the old number by itself; +6: a take still being captured, left out of a scan; +4: Colours, its two choices and its hint (#2128)
  // Over the prompt with #2262's refusals while a queued demo's job runs, and
  // #1735's kept-row and Add its maps lines and #2444's queued copies: its size
  // (656) plus 3%.
  'strings/workspace.js': 680,
  'overview_draw.js': 908,
  'master_pane.js': 922, // +8: setAddPiecesHandler, what Add its maps beside a row's "Already split" runs, its logic in queue_split.js (#1735); +3: a field of Configuration or Render keeps its arrows, and nav.js's isPageCovered, so they leave the queue alone under a page of the new look (#2462); +22: the new look's hooks (the queue's rows as cards, its kills filters), their logic in demo_card.js, demos_page.js and demos_filters.js (the UI facelift)
  'queue_scan.js': 603, // one job: a scan from its click to its rows in the queue; +3: the open demo drawn again before the copies are settled, one call and why
  'project_session.js': 830, // +2: how many projects were opened, which Start Capture Batch looks at after each wait; +7: it says when the project is saved or left, so a batch's marks are settled (batch_marks.js); +100: a save that outlasts its project (snapshotToSave, writeSession; whose turn it is in project_file_writes.js), a file that isn't a project told before anything is replaced, the question asked again once a slow drive has read the next one and that read again when it was saved meanwhile (readToOpen), and the scan that holds the project, its logic in queue_scan.js; +18: whether every project being opened is read yet, for a batch caught up on meanwhile, and a save to another file or a switch to .dodstudio told to the batch running from it; +17: every way of replacing the project also asks refuseDuringDemoJobs, again after the prompt and the picker, its logic in queue_demo_jobs.js (#2262)
  'finish_clips.js': 730, // +14: the wiring of each batch's own render settings, kept in batch_render_settings.js, and of the args box read while it is typed in, in half_typed.js; its size (696) plus 3%: past 600 with a batch's take that a scan or a Start by hand has in hand (#440), still one job
  'project_demos.js': 673, // +6: a row in use stays at its file, the rule in demo_in_use.js; its size (648) plus 3%: past 600 with Locate… scanning a better copy in a damaged row's place (#1972) and pointing rows at copies on this PC (#1993), still one job, demos that went missing, moved or changed
};

/** A file's line count as these ceilings measure it (a trailing newline counts one more). */
function lineCount(file) {
  return readFileSync(path.join(SRC, file), 'utf8').split('\n').length;
}

/** Every non-test `.js` file under src/, as its path from there with `/`
 *  separators; test fixtures are data, not code. */
function sourceFiles(dir = SRC) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.name === 'test_fixtures') return [];
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return sourceFiles(p);
    return e.name.endsWith('.js') && !e.name.endsWith('.test.js') ? [path.relative(SRC, p).split(path.sep).join('/')] : [];
  });
}

/** True when `ceiling` sits more than MAX_ROOM_PERCENT above `lines`. */
function hasTooMuchRoom(ceiling, lines) {
  return ceiling * 100 > lines * (100 + MAX_ROOM_PERCENT);
}

describe('hot frontend files', () => {
  for (const [file, ceiling] of Object.entries(CEILINGS)) {
    it(`${file} stays under ${ceiling} lines`, () => {
      expect(lineCount(file)).toBeLessThanOrEqual(ceiling);
    });

    it(`${file}'s ceiling of ${ceiling} leaves at most ${MAX_ROOM_PERCENT}% unused room`, () => {
      const lines = lineCount(file);
      expect(hasTooMuchRoom(ceiling, lines), `${lines} lines: lower the ceiling to ${Math.round(lines * 1.03)}`).toBe(false);
    });
  }

  it(`every file over ${PROMPT_LINES} lines has a ceiling`, () => {
    const missing = sourceFiles()
      .filter((f) => !(f in CEILINGS))
      .filter((f) => lineCount(f) > PROMPT_LINES);
    expect(missing).toEqual([]);
  });

  it('measures the files in subfolders too', () => {
    expect(sourceFiles()).toContain('strings/capture_config.js');
    expect(sourceFiles()).toContain('ipc_bridge.js');
    expect(sourceFiles().some((f) => f.includes('test_fixtures') || f.endsWith('.test.js'))).toBe(false);
  });

  it('measures room against the file\'s size', () => {
    expect(hasTooMuchRoom(1050, 1000)).toBe(false);
    expect(hasTooMuchRoom(1051, 1000)).toBe(true);
  });
});
