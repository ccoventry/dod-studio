// The text that says a count picks the singular or plural word by it (#2302):
// each line is a catalog function, its arguments for a count, and what it says
// for 1 and for 2. studio/src/plural.js picks the word; source-checks'
// plural_brackets_js.rs keeps "word(s)" out of the text.
import { describe, expect, it } from 'vitest';
import { STRINGS } from './strings.js';
import { gapsSentence } from './hd_coverage.js';
import * as PROJECT_LOG from './project_log.js';

const names = (n) => (n === 1 ? ['a.dem'] : ['a.dem', 'b.dem']);
const skipped = (n) => names(n).map((name) => ({ name, reason: 'too short' }));
const at = (path) => path.split('.').reduce((o, key) => o[key], STRINGS);

// [catalog path, (count) => arguments, text for 1, text for 2]
const CATALOG = [
  ['WORKSPACE.headingCheckLog', (n) => ['Anzio', n, true], '[queue] Group box: ticked 1 demo under "Anzio"', '[queue] Group box: ticked 2 demos under "Anzio"'],
  ['WORKSPACE.rangeCheckLog', (n) => [n, true], '[queue] Shift-click: ticked 1 demo in a row', '[queue] Shift-click: ticked 2 demos in a row'],
  ['WORKSPACE.totalsLabel', (n) => [0, n], 'Total: 0 of 1 demo', 'Total: 0 of 2 demos'],
  ['TEAMS.unreadNote', (n) => [n], '1 demo in the queue was scanned before teams were read.', '2 demos in the queue were scanned before teams were read.'],
  ['MAIN.loadedDemosToast', (n) => [n], 'Loaded 1 demo from project file', 'Loaded 2 demos from project file'],
  ['REVIEW.libraryBroughtInToast', (n) => [names(n), n], 'Brought in your saved Review marks: 1 highlight in a.dem.', 'Brought in your saved Review marks: 2 highlights in 2 demos.'],
  ['MAIN.relocatedDemosToast', (n) => [n], 'Updated the location of 1 moved demo.', 'Updated the location of 2 moved demos.'],
  ['MAIN.missingDemosToast', (n) => [names(n)], '1 demo in this project could not be found: a.dem. Its highlights can\'t be captured until it\'s back.', '2 demos in this project could not be found: a.dem, b.dem. Their highlights can\'t be captured until they\'re back.'],
  ['MAIN.leftMissingToast', (n) => [names(n)], 'Left 1 moved demo as missing: a.dem. Each row has a Use found copy button.', 'Left 2 moved demos as missing: a.dem, b.dem. Each row has a Use found copy button.'],
  ['MAIN.rescanCarryToast', (n) => [n, n], 'Rescan kept the marks, notes, status and kill ranges of the 1 highlight with work on it.', 'Rescan kept the marks, notes, status and kill ranges of all 2 highlights with work on them.'],
  ['MAIN.rescanCarryToast', (n) => [0, n], 'Rescan kept the work on 0 of 1 highlight. The other 1 couldn\'t be matched in the new scan: its marks and notes stay with the demo and come back if a later scan matches it. View Logs lists it.', 'Rescan kept the work on 0 of 2 highlights. The other 2 couldn\'t be matched in the new scan: their marks and notes stay with the demo and come back if a later scan matches them. View Logs lists them.'],
  ['MAIN.rescanCarryToast', (n) => [2, n + 2], 'Rescan kept the work on 2 of 3 highlights. The other 1 couldn\'t be matched in the new scan: its marks and notes stay with the demo and come back if a later scan matches it. View Logs lists it.', 'Rescan kept the work on 2 of 4 highlights. The other 2 couldn\'t be matched in the new scan: their marks and notes stay with the demo and come back if a later scan matches them. View Logs lists them.'],
  ['MAIN.rescanCarryLog', (n) => [0, n, n], '[rescan] kept the work on 0 of 1 highlight across 1 demo', '[rescan] kept the work on 0 of 2 highlights across 2 demos'],
  ['MAIN.splitCarryToast', (n) => ['m.dem', n, n], 'm.dem: kept the marks, notes, status and kill ranges of the 1 highlight with work on it.', 'm.dem: kept the marks, notes, status and kill ranges of all 2 highlights with work on them.'],
  ['MAIN.splitCarryToast', (n) => ['m.dem', 0, n], 'm.dem: kept the work on 0 of 1 highlight. The other 1 couldn\'t be matched in the split demos; its marks and notes are listed in the activity log (View Logs).', 'm.dem: kept the work on 0 of 2 highlights. The other 2 couldn\'t be matched in the split demos; their marks and notes are listed in the activity log (View Logs).'],
  ['MAIN.splitCarryToast', (n) => ['m.dem', 2, n + 2], 'm.dem: kept the work on 2 of 3 highlights. The other 1 couldn\'t be matched in the split demos; its marks and notes are listed in the activity log (View Logs).', 'm.dem: kept the work on 2 of 4 highlights. The other 2 couldn\'t be matched in the split demos; their marks and notes are listed in the activity log (View Logs).'],
  ['MAIN.splitCarryToast', (n) => ['m.dem', 0, n, 'm_1.dem'], 'm.dem: kept the work on 0 of 1 highlight. The other 1 couldn\'t be matched in the split demos: its marks and notes stay with m_1.dem and come back if a later scan matches it. View Logs lists it.', 'm.dem: kept the work on 0 of 2 highlights. The other 2 couldn\'t be matched in the split demos: their marks and notes stay with m_1.dem and come back if a later scan matches them. View Logs lists them.'],
  ['WORKSPACE.reasonSetAside', (n) => [n], 'work on 1 highlight its last scan couldn\'t match', 'work on 2 highlights its last scan couldn\'t match'],
  ['MAIN.leftOutNote', (n) => [n], ' On 1 highlight part of the work set aside earlier was left out, because it has its own; View Logs says what.', ' On 2 highlights part of the work set aside earlier was left out, because they have their own; View Logs says what.'],
  ['MAIN.splitCarryLog', (n) => ['m.dem', 0, n, ['m_1.dem', 'm_2.dem']], '[split] m.dem -> m_1.dem, m_2.dem: kept the work on 0 of 1 highlight', '[split] m.dem -> m_1.dem, m_2.dem: kept the work on 0 of 2 highlights'],
  ['MAIN.captureFirstMapOnly', (n) => [n], '[capture] Capturing only the first map of 1 demo that recorded more than one map; split it to capture the maps after it', '[capture] Capturing only the first map of 2 demos that recorded more than one map; split them to capture the maps after it'],
  ['MAIN.skippedDemosToast', (n) => [skipped(n)], '1 demo could not be read and was skipped: a.dem (too short)', '2 demos could not be read and were skipped: a.dem (too short); b.dem (too short)'],
  ['MAIN.scanCompleteToast', (n) => [n], 'Scan complete (1 demo found)', 'Scan complete (2 demos found)'],
  ['MAIN.scanCompleteToast', (n) => [n, 4], 'Scan complete (1 new or changed demo found, 4 already in the queue and unchanged)', 'Scan complete (2 new or changed demos found, 4 already in the queue and unchanged)'],
  ['MAIN.scanCancelledToast', (n) => [n], 'Scan cancelled (1 demo added before cancel)', 'Scan cancelled (2 demos added before cancel)'],
  ['MAIN.filterScopeNote', (n) => [0, n], ' (search filter active — only considered 0 of 1 demo in the queue)', ' (search filter active — only considered 0 of 2 demos in the queue)'],
  ['MAIN.removedUntrackedToast', (n) => [n, '', ''], 'Removed 1 untracked demo.', 'Removed 2 untracked demos.'],
  ['MAIN.clearUntrackedLog', (n) => [n, '', '', 'a.dem'], '[queue] Clear Untracked: removed 1 demo. — a.dem', '[queue] Clear Untracked: removed 2 demos. — a.dem'],
  ['MAIN.allSelectedHiddenToast', (n) => [n], 'The selected demo is hidden by the current search — nothing visible to remove.', 'All 2 selected demos are hidden by the current search — nothing visible to remove.'],
  ['MAIN.hiddenCheckedNote', (n) => [n], ' (1 other selected demo hidden by the search filter was left untouched)', ' (2 other selected demos hidden by the search filter were left untouched)'],
  ['MAIN.removeSelectedConfirm', (n) => [n, ''], 'Remove 1 selected demo from the queue?', 'Remove 2 selected demos from the queue?'],
  ['MAIN.removedSelectedToast', (n) => [false, n, ''], 'Removed 1 demo from the queue.', 'Removed 2 demos from the queue.'],
  ['MAIN.clearSelectedLog', (n) => [n, '', '', 'a.dem'], '[queue] Clear Selected: removed 1 demo. — a.dem', '[queue] Clear Selected: removed 2 demos. — a.dem'],
  ['MAIN.clearSummaryUntracked', (n) => ['removes', n], 'This removes 1 demo. It has no tracked work on it. This cannot be undone.', 'This removes 2 demos. None currently have tracked work on them. This cannot be undone.'],
  ['MAIN.clearSummaryTracked', (n) => ['removes', n, n], 'This removes 1 demo — it has tracked work (a Pending/Captured/Rendered status, a note, or an edited kill range) that will be lost. This cannot be undone.', 'This removes 2 demos — 2 of them have tracked work (a Pending/Captured/Rendered status, a note, or an edited kill range) that will be lost. This cannot be undone.'],
  ['MAIN.clearSummaryTracked', (n) => ['removes', 3, n], 'This removes 3 demos — 1 of them has tracked work (a Pending/Captured/Rendered status, a note, or an edited kill range) that will be lost. This cannot be undone.', 'This removes 3 demos — 2 of them have tracked work (a Pending/Captured/Rendered status, a note, or an edited kill range) that will be lost. This cannot be undone.'],
  ['MAIN.removeAllConfirm', (n) => [n, ''], 'Remove 1 demo from the queue? It has no tracked work on it.', 'Remove 2 demos from the queue? None have tracked work on them.'],
  ['MAIN.clearedAllToast', (n) => [false, n, ''], 'Cleared 1 demo from the queue.', 'Cleared 2 demos from the queue.'],
  ['MAIN.clearAllLog', (n) => [n, '', '', 'a.dem'], '[queue] Clear All: removed 1 demo. — a.dem', '[queue] Clear All: removed 2 demos. — a.dem'],
  ['RESCAN_RECENT.doneLog', (n) => ['p', n, '1 s', 'b'], '[rescan] p: 1 demo rescanned in 1 s and saved (backup: b)', '[rescan] p: 2 demos rescanned in 1 s and saved (backup: b)'],
  ['RESCAN_RECENT.stoppedLog', (n) => [n], '[rescan] stopped by Cancel; 1 session left as it was', '[rescan] stopped by Cancel; 2 sessions left as they were'],
  ['CAPTURE_CONFIG.importedCfgToast', (n) => [n], 'Imported 1 command from the config.', 'Imported 2 commands from the config.'],
  ['CAPTURE_CONFIG.outputRowsCheckedLog', (n) => [n, 0, 5], 'Capture Output: checked 1 folder, 0 with a problem, in 5 ms', 'Capture Output: checked 2 folders, 0 with a problem, in 5 ms'],
  ['SETTING_VALUES.shown', (n) => [0, n], '0 of 1 setting shown.', '0 of 2 settings shown.'],
  ['COVERED_DEMOS.cutOffToast', (n) => [names(n).map((name) => ({ name, keepers: ['whole.dem'] }))], "a.dem wasn't added: it is a copy of whole.dem that was cut off before its end.", "2 demos weren't added, because they are copies that were cut off before their end: a.dem (of whole.dem), b.dem (of whole.dem)."],
  ['COVERED_DEMOS.leftOutLog', (n) => ['a.dem', n, ['b.dem'], 0], '[copies] not added: a.dem, its 1 highlight is in b.dem', '[copies] not added: a.dem, its 2 highlights are all in b.dem'],
  ['COVERED_DEMOS.replacedLog', (n) => ['a.dem', n, ['b.dem'], 0], '[copies] replaced: a.dem, its 1 highlight is in b.dem', '[copies] replaced: a.dem, its 2 highlights are all in b.dem'],
  ['COVERED_DEMOS.removedLog', (n) => ['a.dem', n, ['b.dem'], 0], '[copies] removed from the project: a.dem, its 1 highlight is in b.dem', '[copies] removed from the project: a.dem, its 2 highlights are all in b.dem'],
  ['COVERED_DEMOS.offerLog', (n) => [n, 5], '[copies] asking whether to remove 1 demo that is a copy of others (5 ms)', '[copies] asking whether to remove 2 demos that are copies of others (5 ms)'],
  ['COVERED_DEMOS.keptLog', (n) => [n], '[copies] kept 1 demo that is a copy of others; not asked about again in this project', '[copies] kept 2 demos that are copies of others; not asked about again in this project'],
  ['COVERED_DEMOS.removedToast', (n) => [1, { overruled: n }], 'Removed 1 copy from the project; no file was deleted. On 1 highlight the status is now the one from the copy that left, which was captured or rendered.', 'Removed 1 copy from the project; no file was deleted. On 2 highlights the status is now the one from the copy that left, which was captured or rendered.'],
  ['NOTIFICATIONS.demoLoadingBody', (n) => [1, 1, n], '1 clip on this demo · 1 of 1 clip total', '1 clip on this demo · 1 of 2 clips total'],
  ['NOTIFICATIONS.fastForwardToClipBody', (n) => [1, 1, 1, n], 'Fast-forwarding to clip 1 of 1 · 1 of 1 clip total', 'Fast-forwarding to clip 1 of 1 · 1 of 2 clips total'],
  ['OPENED_FILES.analyzerChoiceLog.added', (n) => [n], 'Open from Explorer: 1 more demo joined the open question', 'Open from Explorer: 2 more demos joined the open question'],
  ['OPENED_FILES.analyzerChoiceLog.lateCopy', (n) => [n, 'pick'], 'Open from Explorer: 1 demo that came too late for the question was not opened (a demo was picked)', 'Open from Explorer: 2 demos that came too late for the question were not opened (a demo was picked)'],
  ['OPENED_FILES.notOpenedLog', (n) => [n], 'Open from Explorer: 1 project of the batch was not opened (one project per window)', 'Open from Explorer: 2 projects of the batch were not opened (one project per window)'],
  ['OPENED_FILES.noProjectOpenedToast', (n) => [names(n)], 'a.dem was not opened.', 'a.dem, b.dem were not opened.'],
  ['MISSING_DEMOS.lookStartLog', (n) => [n], '[project] Look again: 1 missing demo', '[project] Look again: 2 missing demos'],
  ['MISSING_DEMOS.foundLog', (n) => [n, []], '[project] found 1 moved demo, asking', '[project] found 2 moved demos, asking'],
  ['MISSING_DEMOS.answerLog', (n) => [0, n], '[project] using 0 of 1 found demo', '[project] using 0 of 2 found demos'],
  ['MISSING_DEMOS.othersLog', (n) => [{ located: 'a.dem', others: n, found: 0, ms: 5 }], '[project] located a.dem; looked near it for 1 other missing demo: 0 found, in 5 ms', '[project] located a.dem; looked near it for 2 other missing demos: 0 found, in 5 ms'],
  ['MISSING_DEMOS.othersSkippedLog', (n) => [n, 'busy'], '[project] didn\'t look for the 1 other missing demo: busy', '[project] didn\'t look for the 2 other missing demos: busy'],
  ['MISSING_DEMOS.relocatedLog', (n) => [n, 0, 5], '[project] pointed 1 demo at the files found, 0 no longer usable, in 5 ms', '[project] pointed 2 demos at the files found, 0 no longer usable, in 5 ms'],
  ['QUEUE_ATTENTION.shownLog', (n) => [n, {}], '[attention] 1 demo needs attention: nothing', '[attention] 2 demos need attention: nothing'],
  ['QUEUE_ATTENTION.openedLog', (n) => [n], '[attention] Review & fix opened with 1 row', '[attention] Review & fix opened with 2 rows'],
  ['QUEUE_ATTENTION.allStartLog', (n) => ['Split', n], '[attention] Split all: 1 demo', '[attention] Split all: 2 demos'],
  ['QUEUE_ATTENTION.dismissAllLog', (n) => ['split', n], '[attention] dismissed all split: 1 row', '[attention] dismissed all split: 2 rows'],
  ['QUEUE_ATTENTION.removeAllStartLog', (n) => [n, 0], '[attention] Remove all: 1 demo, 0 with work', '[attention] Remove all: 2 demos, 0 with work'],
  ['HIGHLIGHTS.rangeCheckLog', (n) => [n, true], '[highlights] Shift-click: ticked 1 highlight in a row', '[highlights] Shift-click: ticked 2 highlights in a row'],
  ['HIGHLIGHTS.fallbackKillCount', (n) => [n], '1 kill', '2 kills'],
  ['HIGHLIGHTS.mergedBadgeTitle', (n) => [n + 1], 'Merged with 1 other highlight into one take — they were recorded together and share this take folder.', 'Merged with 2 other highlights into one take — they were recorded together and share this take folder.'],
  ['PLAYERS.readingPlayers', (n) => [0, n], 'Reading the queue\'s players… 0 of 1 demo', 'Reading the queue\'s players… 0 of 2 demos'],
  ['REVIEW.nothingLeftAfterSkip', (n) => [n], 'Nothing is left to review without the skipped demo.', 'Nothing is left to review without the skipped demos.'],
  ['RENDER.findMovedDone', (n) => [{ moved: 0, notFound: 0, total: n }], 'No moved videos found: the 1 video is where it was rendered.', 'No moved videos found: all 2 are where they were rendered.'],
  ['RENDER.recoveredJobsToast', (n) => [0, n], 'Recovered 0 completed, 1 pending render job.', 'Recovered 0 completed, 2 pending render jobs.'],
  ['RENDER.recoveredStatus', (n) => [n], 'Status: Render batch recovered — 1 take queued', 'Status: Render batch recovered — 2 takes queued'],
  ['RENDER.scanCompleteStatus', (n) => [n], 'Status: Scan complete — 1 take found', 'Status: Scan complete — 2 takes found'],
  ['RENDER.highlightsMarkedRendered', (n) => [n], '1 highlight marked Rendered.', '2 highlights marked Rendered.'],
  ['RENDER.cancelQueuedClickedLog', (n) => [n], '[render] Cancel Queued clicked with 1 queued row', '[render] Cancel Queued clicked with 2 queued rows'],
  ['RENDER.cancelQueuedDoneLog', (n) => [n], '[render] Cancel Queued: 1 row cancelled', '[render] Cancel Queued: 2 rows cancelled'],
  ['RENDER.exportEdlLog', (n) => [n, 0], 'Exported VEGAS EDL: 1 clip, 0 left out', 'Exported VEGAS EDL: 2 clips, 0 left out'],
  ['RENDER.relinkBackupReadLog', (n) => [n, 0], '[vegas-relink] backup read: 1 render matched, 0 not in this project', '[vegas-relink] backup read: 2 renders matched, 0 not in this project'],
  ['RENDER.relinkTargetsMissingNote', (n) => [n], '1 new file not there', '2 new files not there'],
  ['RENDER.relinkSavedLog', (n) => ['r.json', 3, n, 'x', 5], '[vegas-relink] saved r.json: 3 moved, 1 name reused by more than one video, x, in 5 ms', '[vegas-relink] saved r.json: 3 moved, 2 names reused by more than one video, x, in 5 ms'],
  ['RENDER_CLOSE_MODAL.logLine', (n) => [n, true], 'Close asked while 1 render ran: closed, stopping it', 'Close asked while 2 renders ran: closed, stopping them'],
  ['REPORT.filesGoneLog', (n) => [n], 'Report a problem: 1 ticked file was gone when saving; the report says so', 'Report a problem: 2 ticked files were gone when saving; the report says so'],
  ['CAPTURE.takesFoundMissing', (n) => [0, n, { missing: n }], '0/1 take found on disk — 1 missing.', '0/2 takes found on disk — 2 missing.'],
  ['CAPTURE.takesRenderStudioMiss', (n) => [0, n, 0], '0/1 take captured, but 0 won\'t be seen by Render Studio.', '0/2 takes captured, but 0 won\'t be seen by Render Studio.'],
  ['CAPTURE.allTakesVerified', (n) => [n], '1 take verified on disk.', 'All 2 takes verified on disk.'],
  ['CAPTURE.highlightsMarkedCaptured', (n) => [n], ' 1 highlight marked Captured.', ' 2 highlights marked Captured.'],
  ['BATCH_CATCH_UP.caughtUp', (n) => [n, 3, n + 1, 1], 'A capture batch ran while DoD Studio was closed: 1 of 3 clips is on disk. 1 highlight marked Captured. 1 highlight marked Rendered: its clip was finished before it closed.', 'A capture batch ran while DoD Studio was closed: 2 of 3 clips are on disk. 2 highlights marked Captured. 1 highlight marked Rendered: its clip was finished before it closed.'],
  ['BATCH_CATCH_UP.caughtUp', (n) => [n, 3, n, n], 'A capture batch ran while DoD Studio was closed: 1 of 3 clips is on disk. 1 highlight marked Rendered: its clip was finished before it closed.', 'A capture batch ran while DoD Studio was closed: 2 of 3 clips are on disk. 2 highlights marked Rendered: their clips were finished before it closed.'],
  ['BATCH_CATCH_UP.stoppedEarly', (n) => [n], ' 1 not marked Captured: its video stops early (partial take).', ' 2 not marked Captured: their video stops early (partial takes).'],
  ['BATCH_CATCH_UP.toRender', (n) => [n, true], " 1 clip isn't copied to an export folder yet: press Scan for Takes in the Render tab, tick Skip on each new row to keep it as recorded, and press Start Render Batch.", " 2 clips aren't copied to an export folder yet: press Scan for Takes in the Render tab, tick Skip on each new row to keep it as recorded, and press Start Render Batch."],
  ['BATCH_CATCH_UP.toRender', (n) => [n], ' 1 clip still needs rendering: press Scan for Takes and Start Render Batch in the Render tab.', ' 2 clips still need rendering: press Scan for Takes and Start Render Batch in the Render tab.'],
  ['BATCH_RESUME.message', (n) => [n, 3, 3 - n], 'A capture batch stopped before the end while DoD Studio was closed. 1 of 3 clips is on disk and marked Captured; 2 clips were not captured.', 'A capture batch stopped before the end while DoD Studio was closed. 2 of 3 clips are on disk and marked Captured; 1 clip was not captured.'],
  ['BATCH_UNTICK.logLine', (n) => [n, n], 'Capture batch ended: unticked 1 captured highlight, left 1 short one ticked.', 'Capture batch ended: unticked 2 captured highlights, left 2 short ones ticked.'],
  ['CAPTURE_PROGRESS.endLog', (n) => ['completed', '1 s', n, n], '[capture] completed after 1 s: 1 of 1 clip captured', '[capture] completed after 1 s: 2 of 2 clips captured'],
  ['THEMED_CONFIRM_MODAL.mergedLog', (n) => ['Copies', n, 2], '[dialog] "Copies" now lists 1 item, added by 2 scans', '[dialog] "Copies" now lists 2 items, added by 2 scans'],
  ['THEMED_CONFIRM_MODAL.mergedAskedAgainLog', (n) => ['Copies', n], '[dialog] "Copies" asked again with 1 item, after another dialog took its place', '[dialog] "Copies" asked again with 2 items, after another dialog took its place'],
  ['SCAN_PROGRESS.startLog', (n) => [n], '[scan] started: 1 path to read', '[scan] started: 2 paths to read'],
  ['SCAN_PROGRESS.endLog', (n) => ['finished', '1 s', n, 0], '[scan] finished after 1 s: 1 demo read, 0 unchanged', '[scan] finished after 1 s: 2 demos read, 0 unchanged'],
  ['ANALYZER.groupLabelWithCount', (n) => ['Allies', n], 'Allies — 1 player', 'Allies — 2 players'],
  ['ANALYZER.distanceMeasured', (n) => [0, n], '0 of 1 kill', '0 of 2 kills'],
  ['ANALYZER.killMapCoverage', (n) => [0, n], '0 of 1 death shown.', '0 of 2 deaths shown.'],
  ['SPLIT.readingLengths', (n) => [0, n, 'a.dem'], 'Reading map lengths: 0 of 1 demo (a.dem)', 'Reading map lengths: 0 of 2 demos (a.dem)'],
  ['SPLIT.cancelledListed', (n) => [0, n], 'Cancelled: 0 of 1 demo with more than one map listed.', 'Cancelled: 0 of 2 demos with more than one map listed.'],
  ['REPAIR.carryToast', (n) => ['m.dem', n, n], 'm.dem: kept the marks, notes, status and kill ranges of the 1 highlight with work on it.', 'm.dem: kept the marks, notes, status and kill ranges of all 2 highlights with work on them.'],
  ['REPAIR.carryToast', (n) => ['m.dem', 0, n], 'm.dem: kept the work on 0 of 1 highlight. The other 1 couldn\'t be matched in the repaired demo; its marks and notes are listed in the activity log (View Logs).', 'm.dem: kept the work on 0 of 2 highlights. The other 2 couldn\'t be matched in the repaired demo; their marks and notes are listed in the activity log (View Logs).'],
  ['REPAIR.carryToast', (n) => ['m.dem', 0, n, 'm_repaired.dem'], 'm.dem: kept the work on 0 of 1 highlight. The other 1 couldn\'t be matched in the repaired demo: its marks and notes stay with m_repaired.dem and come back if a later scan matches it. View Logs lists it.', 'm.dem: kept the work on 0 of 2 highlights. The other 2 couldn\'t be matched in the repaired demo: their marks and notes stay with m_repaired.dem and come back if a later scan matches them. View Logs lists them.'],
  ['COVERED_DEMOS.eitherDamagedToast', (n) => [names(n).map((name) => ({ name, keepers: ['c.dem'] }))], 'a.dem and c.dem start the same but end differently, so one of them is a damaged copy. DoD Studio can\'t tell which, so both are in the queue: keep the one you trust.', '2 demos start the same as another in the queue but differ later on, so one of each two is a damaged copy: a.dem (and c.dem), b.dem (and c.dem). DoD Studio can\'t tell which, so all are in the queue.'],
  ['COVERED_DEMOS.setAsideMovedToast', (n) => [n, 'a.dem', 'b.dem'], 'The marks and notes on 1 highlight that the last scan of a.dem couldn\'t match are now on b.dem.', 'The marks and notes on 2 highlights that the last scan of a.dem couldn\'t match are now on b.dem.'],
  ['REPAIR.carryToast', (n) => ['m.dem', 2, n + 2], 'm.dem: kept the work on 2 of 3 highlights. The other 1 couldn\'t be matched in the repaired demo; its marks and notes are listed in the activity log (View Logs).', 'm.dem: kept the work on 2 of 4 highlights. The other 2 couldn\'t be matched in the repaired demo; their marks and notes are listed in the activity log (View Logs).'],
  ['REPAIR.auditorRepairStartLog', (n) => [n], '[repair] Auditor: repairing 1 checked demo', '[repair] Auditor: repairing 2 checked demos'],
  ['REPAIR.auditorRepairDoneLog', (n) => [0, n, '1 s'], '[repair] Auditor: 0 of 1 checked demo repaired in 1 s', '[repair] Auditor: 0 of 2 checked demos repaired in 1 s'],
  ['REPAIR.carryLog', (n) => ['m.dem', 0, n, 'm_fixed.dem'], '[repair] m.dem -> m_fixed.dem: kept the work on 0 of 1 highlight', '[repair] m.dem -> m_fixed.dem: kept the work on 0 of 2 highlights'],
  ['HD.cellSummary', (n) => [n, '2 MB'], '1 file, 2 MB', '2 files, 2 MB'],
  ['HD.cellSummaryOf', (n) => [0, n, '2 MB'], '0 of 1 file, 2 MB', '0 of 2 files, 2 MB'],
  ['HD.mapsSummaryEvery', (n) => [n], 'The 1 map gets map textures and skies.', 'All 2 maps get map textures and skies.'],
  ['HD.mapsSummary', (n) => [n, 3], '1 of 3 maps gets map textures and skies.', '2 of 3 maps get map textures and skies.'],
  ['HD.mapsSummary', (n) => [0, n], '0 of 1 map get map textures and skies.', '0 of 2 maps get map textures and skies.'],
  ['HD.missesLoads', (n) => [n, 'sprite'], '1 frame', '2 frames'],
  ['HD.missesLoads', (n) => [n, 'world'], '1 load', '2 loads'],
  ['OVERVIEWS.footer', (n) => ['dod_anzio', n, n], 'dod_anzio: 1 area, 1 floor piece', 'dod_anzio: 2 areas, 2 floor pieces'],
  ['OVERVIEWS.backedUp', (n) => [n], "Kept 1 file that wasn't DoD Studio's last save in dodstudio_backup first (hover for where).", "Kept 2 files that weren't DoD Studio's last save in dodstudio_backup first (hover for where)."],
];

// [project_log.js function, (count) => arguments, text for 1, text for 2]
const PROJECT_LOG_LINES = [
  ['projectSavedLine', (n) => ['p.dodstudio', n], '[project] saved p.dodstudio: 1 demo', '[project] saved p.dodstudio: 2 demos'],
  ['projectOpenedLine', (n) => ['p.dodstudio', n], '[project] opened p.dodstudio: 1 demo', '[project] opened p.dodstudio: 2 demos'],
  ['batchReleasedLine', (n) => [5, n], '[project] the batch ended after 5 ms: released, 1 attempt refused', '[project] the batch ended after 5 ms: released, 2 attempts refused'],
  ['missingDemosLine', (n) => [n, 0, 0], '[project] the 1 demo is where the project says', '[project] all 2 demos are where the project says'],
  ['missingDemosLine', (n) => [3, n, 0], '[project] 1 of 3 demos is missing, 0 found elsewhere', '[project] 2 of 3 demos are missing, 0 found elsewhere'],
  ['missingDemosLine', (n) => [n, n, 0], '[project] 1 of 1 demo is missing, 0 found elsewhere', '[project] 2 of 2 demos are missing, 0 found elsewhere'],
  ['demoFilesRecheckedLine', (n) => [{ checked: n, gone: [], back: [], found: 0, elapsedMs: 5 }], '[project] looked at 1 demo file again in 5 ms: 0 gone, 0 of them found elsewhere; 0 back', '[project] looked at 2 demo files again in 5 ms: 0 gone, 0 of them found elsewhere; 0 back'],
  ['reviewSkippedMissingLine', (n) => ['a.dem', n], '[review] skipped a.dem: its file is missing; reviewing the other 1 demo', '[review] skipped a.dem: its file is missing; reviewing the other 2 demos'],
  ['changedDemosLine', (n) => [n, false], '[project] 1 demo changed since it was scanned, left as it is', '[project] 2 demos changed since they were scanned, left as they are'],
  ['rendersPickedUpLine', (n) => [n, n, 5], '[project] read the render history of 1 take folder: 1 video new to the project (5 ms)', '[project] read the render history of 2 take folders: 2 videos new to the project (5 ms)'],
  ['goneSavedOnOpenLine', (n) => ['p.dodstudio', n], '[project] saved p.dodstudio with the 1 take noted as deleted', '[project] saved p.dodstudio with the 2 takes noted as deleted'],
  ['rendersSavedOnOpenLine', (n) => ['p.dodstudio', n, n], '[project] saved p.dodstudio with the 1 video found in its take folders; 1 highlight now Rendered', '[project] saved p.dodstudio with the 2 videos found in its take folders; 2 highlights now Rendered'],
  ['rendersPickUpFailedLine', (n) => [n], '[project] could not read the render history of 1 take folder', '[project] could not read the render history of 2 take folders'],
  ['projectEdlStartLine', (n) => [n, 0, 'all'], '[project] exporting VEGAS EDL: 0 of 1 recorded video (all)', '[project] exporting VEGAS EDL: 0 of 2 recorded videos (all)'],
  ['projectEdlExportedLine', (n) => [n, 'all', 0, 0, 5], '[project] exported VEGAS EDL of 1 video (all): 0 missing, 0 left out, 5 ms', '[project] exported VEGAS EDL of 2 videos (all): 0 missing, 0 left out, 5 ms'],
  ['projectEdlNotWrittenLine', (n) => ['missing', n, 'all', 5], '[project] VEGAS export (all) wrote no EDL: none of the 1 video found, 5 ms', '[project] VEGAS export (all) wrote no EDL: none of the 2 videos found, 5 ms'],
  ['projectUpdatedLine', (n) => ['p.dodstudio', { clips: n, takesFound: n, takesNotFound: 0 }, 'b'], '[project] updated p.dodstudio: 1 clip, 1 take found, 0 not found, backup b', '[project] updated p.dodstudio: 2 clips, 2 takes found, 0 not found, backup b'],
  ['projectNewerLine', (n) => ['p.dodstudio', 9, n], '[project] p.dodstudio is format 9, newer than this build: keeping 1 unknown key', '[project] p.dodstudio is format 9, newer than this build: keeping 2 unknown keys'],
];

describe('catalog text with a count (#2302)', () => {
  it.each(CATALOG)('%s says the word that fits 1 and 2', (path, args, one, two) => {
    expect(at(path)(...args(1))).toBe(one);
    expect(at(path)(...args(2))).toBe(two);
  });
});

describe('a big number (part of #2273)', () => {
  it('has commas whatever separators and digits the PC uses', () => {
    const { toLocaleString } = Number.prototype;
    Number.prototype.toLocaleString = function onGermanPc(locale) { return toLocaleString.call(this, locale ?? 'de-DE'); };
    try {
      expect(STRINGS.HD.cellSummary(5164, '2 MB')).toBe('5,164 files, 2 MB');
      expect(STRINGS.HD.cellSummaryOf(1304, 5164, '2 MB')).toBe('1,304 of 5,164 files, 2 MB');
      expect(STRINGS.HD.someOf(1304, 5164, 'map textures')).toBe('1,304 of 5,164 map textures');
      expect(gapsSentence('ultrasharpv2', [{ asset_type: 'world', files: 1304, most: 5164 }])).toContain('1,304 of 5,164 map textures');
      expect(STRINGS.OBS_TEST.readingClip(1200, 43053)).toContain('frame 1,200 of 43,053');
    } finally {
      Number.prototype.toLocaleString = toLocaleString;
    }
  });
});

describe('project log lines with a count (#2302)', () => {
  it.each(PROJECT_LOG_LINES)('%s says the word that fits 1 and 2', (name, args, one, two) => {
    expect(PROJECT_LOG[name](...args(1))).toBe(one);
    expect(PROJECT_LOG[name](...args(2))).toBe(two);
  });
});
