// project_log.js
// The activity log's lines for projects (#873): what was saved or opened,
// and what the check for moved or changed demos found. One line per action,
// with counts; the paths are the ones the user picked.

import { counted, plural } from './plural.js';

/** A project file was written. */
export function projectSavedLine(path, demoCount) {
  return `[project] saved ${path}: ${counted(demoCount, 'demo', 'demos')}`;
}

/** A project file was opened. */
export function projectOpenedLine(path, demoCount) {
  return `[project] opened ${path}: ${counted(demoCount, 'demo', 'demos')}`;
}

/** A project file could not be written or opened. */
export function projectFailedLine(action, path, err) {
  return `[project] could not ${action}${path ? ` ${path}` : ''}: ${err}`;
}

/** A new, empty session replaced the open one. */
export const NEW_SESSION_LINE = '[project] new session';

/** A batch started: the project stays open until it ends. */
export function batchHeldLine() {
  return '[project] a batch started: holding Open, New, Clear and Restart until it ends';
}

/** The batch ended: how long it held the project, and what was turned away. */
export function batchReleasedLine(elapsedMs, refused) {
  return `[project] the batch ended after ${elapsedMs} ms: released, ${counted(refused, 'attempt', 'attempts')} refused`;
}

/** A project change was turned away during a batch. */
export function batchRefusedLine() {
  return '[project] refused a project change: a batch is running';
}

/** A project change was turned away while a scan's demos were still to come. */
export const SCAN_HOLDS_PROJECT_LINE = '[project] refused a project change: a scan is running';

/** What the search for a project's missing demos found. */
export function missingDemosLine(checked, missing, foundElsewhere) {
  if (missing === 0) return `[project] ${plural(checked, 'the 1 demo is', `all ${checked} demos are`)} where the project says`;
  return `[project] ${missing} of ${counted(checked, 'demo', 'demos')} ${plural(missing, 'is', 'are')} missing, ${foundElsewhere} found elsewhere`;
}

/**
 * What a look at the queue's demo files found when something changed
 * (demo_file_recheck.js): `gone` and `back` are the names of the rows whose
 * files went or came back, `found` how many gone ones turned up under another
 * name or folder. Counts always; the names only when there are few.
 */
export function demoFilesRecheckedLine({ checked, gone, back, found, elapsedMs }) {
  const few = (names) => (names.length > 0 && names.length <= 3 ? ` (${names.join(', ')})` : '');
  return `[project] looked at ${checked} demo ${plural(checked, 'file', 'files')} again in ${elapsedMs} ms: `
    + `${gone.length} gone${few(gone)}, ${found} of them found elsewhere; ${back.length} back${few(back)}`;
}

/** Review reached a demo whose file is missing and the user skipped it. */
export function reviewSkippedMissingLine(name, remaining) {
  return `[review] skipped ${name}: its file is missing; reviewing the other ${counted(remaining, 'demo', 'demos')}`;
}

/** What the user chose for a missing demo when Review reached it. */
export function reviewMissingChoiceLine(name, choice) {
  return `[review] ${name} is missing: ${choice}`;
}

/** Demos replaced on disk since they were scanned. */
export function changedDemosLine(count, willRescan) {
  return `[project] ${counted(count, 'demo', 'demos')} changed since ${plural(count, 'it was', 'they were')} scanned${willRescan ? ', rescanning' : `, left as ${plural(count, 'it is', 'they are')}`}`;
}

/** A finished render was added to the project's record of its videos (#1264). */
export function renderRecordedLine(takeKey, outputPath) {
  return `[project] recorded a render of ${takeKey}: ${outputPath}`;
}

/** What opening a project picked up from its take folders' render histories. */
export function rendersPickedUpLine(takes, added, elapsedMs) {
  return `[project] read the render history of ${takes} take ${plural(takes, 'folder', 'folders')}: ${counted(added, 'video', 'videos')} new to the project (${elapsedMs} ms)`;
}

/** Takes of the project that Studio deleted, or that are back, were noted in it. */
export function takesNotedLine(takes, gone) {
  return `[project] noted ${counted(takes, 'take', 'takes')} as ${gone ? 'deleted' : 'there again'}`;
}

/** The renders opening found were the only change, so they were saved with
 *  the open (#1345). */
export function rendersSavedOnOpenLine(path, added, marked) {
  return `[project] saved ${path} with the ${counted(added, 'video', 'videos')} found in its take folders; ${counted(marked, 'highlight', 'highlights')} now Rendered`;
}

/** The takes opening found deleted were the only change, so they were saved
 *  with the open. */
export function goneSavedOnOpenLine(path, gone) {
  return `[project] saved ${path} with the ${counted(gone, 'take', 'takes')} noted as deleted`;
}

/** The take folders' render histories could not be read. */
export function rendersPickUpFailedLine(takes) {
  return `[project] could not read the render history of ${takes} take ${plural(takes, 'folder', 'folders')}`;
}

/** The whole-project VEGAS export began (#1264). */
export function projectEdlStartLine(total, chosen, scope) {
  return `[project] exporting VEGAS EDL: ${chosen} of ${total} recorded ${plural(total, 'video', 'videos')} (${scope})`;
}

/** The whole-project VEGAS export finished. */
export function projectEdlExportedLine(count, scope, missing, skipped, ms) {
  return `[project] exported VEGAS EDL of ${counted(count, 'video', 'videos')} (${scope}): ${missing} missing, ${skipped} left out, ${ms} ms`;
}

/** The whole-project VEGAS export ended without writing an EDL: `why` is
 *  `missing` (no video found), `unreadable` (FFmpeg read no length) or
 *  `cancelled` (the save dialog). */
export function projectEdlNotWrittenLine(why, chosen, scope, ms) {
  const reason = {
    missing: `none of the ${counted(chosen, 'video', 'videos')} found`,
    unreadable: `FFmpeg could not read the length of any video found`,
    cancelled: 'the save dialog was cancelled',
  }[why] || why;
  return `[project] VEGAS export (${scope}) wrote no EDL: ${reason}, ${ms} ms`;
}

/** A save is about to raise a project's format: the backup comes first. */
export function projectBackupStartedLine(path, fromSchema, toSchema) {
  return `[project] updating ${path} from format ${fromSchema} to ${toSchema}: backing it up first`;
}

/** A save found the file changed since this window read or wrote it. */
export function projectChangedOutsideLine(path) {
  return `[project] ${path} was changed outside this window since it was opened or saved here: backing it up before saving over it`;
}

/** A save ended after another project or a new session took its project's place. */
export function projectSavedBehindLine(path, demoCount) {
  return `${projectSavedLine(path, demoCount)}, which is no longer the open one`;
}

/** The backup before a save over the file is on disk. */
export function projectBackedUpLine(backup, elapsedMs) {
  return `[project] backed up to ${backup} (${elapsedMs} ms)`;
}

/** The one-time summary of a project's first save in a newer format. */
export function projectUpdatedLine(path, { clips, takesFound, takesNotFound }, backup) {
  const takes = takesFound === null ? 'takes not checked' : `${counted(takesFound, 'take', 'takes')} found, ${takesNotFound} not found`;
  return `[project] updated ${path}: ${counted(clips, 'clip', 'clips')}, ${takes}, backup ${backup}`;
}

/** A project from a newer build opened: its unknown data is kept, unused. */
export function projectNewerLine(path, schema, keptKeys) {
  return `[project] ${path} is format ${schema}, newer than this build: keeping ${keptKeys} unknown ${plural(keptKeys, 'key', 'keys')}`;
}

/** A save refused because the file needs a newer build to save over it. */
export function projectNeedsCopyLine(path) {
  return `[project] ${path} needs a newer build to save over it: left as it is`;
}
