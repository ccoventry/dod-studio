// project_session.js
// The project file: Save / Load / New Session, the unsaved-changes prompt and
// the session indicator in the header. Moved out of main.js (#683), which
// owns the queue, the take index and the Teams list; they're reassigned
// there, so they're reached through getters and setters rather than held.

import { pickPath, pickSaveFile } from './pick_path.js';
import { defaultProjectsDir, readProjectFile, logFrontendEvent } from './ipc_bridge.js';
import {
  projectSavedLine, projectOpenedLine, projectFailedLine, projectUpdatedLine, projectNewerLine,
  projectNeedsCopyLine, projectSavedBehindLine, NEW_SESSION_LINE, rendersSavedOnOpenLine,
} from './project_log.js';
import {
  openProjectText, buildProjectFile, saveProjectFile, isNewerProject, canSaveOver, isProjectData, ProjectFileError,
} from './project_file.js';
import { savesAsked, savesEnded, textMark } from './project_file_writes.js';
import { updateSummary } from './project_migrations.js';
import { updateStreakVisuals } from './detail_pane.js';
import { clearCheckedPaths } from './master_pane.js';
import { switchNavTab } from './nav.js';
import { streakUid, pruneTakeIndex, markTakesRendered } from './take_index.js';
import { attachCaptures, capturesToSave } from './take_record.js';
import { attachRenders, rendersToSave } from './take_renders.js';
import { createProjectRenders } from './project_renders.js';
import { emptyProjectTeams, normalizeProjectTeams } from './project_teams.js';
import { refreshTeamsPane } from './teams_pane.js';
import { projectFolders } from './project_paths.js';
import { dropOtherPlayersSavedStreaks } from './queue_filters.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { projectSaveDialogOptions, projectCopyDialogOptions, PROJECT_OPEN_FILTERS } from './project_file_type.js';
import { createProjectOpenProgress } from './project_open_progress.js';
import { fileNameOf } from './path_display.js';
import { allHighlights } from './set_aside.js';
import { returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { projectLeft, projectSavedWith, watchProjectState } from './batch_marks.js';
import { unsavedTargetLine } from './unsaved_target.js';
import { fillUnsavedPrompt } from './unsaved_prompt_dom.js';
import { drawOverQuestion } from './themed_confirm.js';
import { closeMovedDemosDialog } from './moved_demos_dialog.js';
import { refuseDuringDemoJobs } from './queue_demo_jobs.js';

/** How long the toasts that say where a backup went, or what a newer file's
 *  save means, stay up: long enough to read a whole path. */
const UPDATE_TOAST_MS = 12000;

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, replaceDemos(demos) main.js's replaceScannedDemos,
 *   loadDemos(demos) make a loaded project's demos the queue and show them,
 *   getTakeIndex()/setTakeIndex(index), getProjectTeams()/setProjectTeams(teams),
 *   checkMissingDemos(projectPath, scanPaths, { onSearch, onSearched }) from
 *   project_demos.js, `onSearch(missing)` called when its folder search
 *   starts and `onSearched` once it is done,
 *   offerRescan() from project_rescan.js, and getReviewSettings()/
 *   setReviewSettings(raw), the Review box's HLTV pick (#828,
 *   review_hltv_picker.js), and onProjectFile(path), told each file opened
 *   or saved (File → Open Recent, #935). offerConvert(path) asks to switch a
 *   loaded `.json` project to `.dodstudio` and resolves its new path or null
 *   (project_convert.js, #528); onProjectRenamed(oldPath, newPath) is told
 *   when it did. refuseDuringBatch() from batch_guard.js says why a project
 *   can't be replaced now and returns true; a queued demo's Split or Repair
 *   holds it too (queue_demo_jobs.js, #2262), and refuseDuringScan() from
 *   queue_scan.js does the same for a scan. onStatusChange() redraws the
 *   tables after highlights' status changed without a click (#1345).
 *   getDemoGroups()/setDemoGroups(raw): the demo groups' decisions
 *   (demo_groups.js, #1646). offerCopies() from queue_covered_demos.js asks
 *   about demos that are copies of others, and getKeptCopies()/
 *   setKeptCopies(raw) are the ones the user kept (#1963). onSavedAs(path) is
 *   told, and waited for, when a save or a switch to `.dodstudio` makes `path`
 *   the project's file.
 */
export function createProjectSession({
  getDemos,
  replaceDemos,
  loadDemos,
  getTakeIndex,
  setTakeIndex,
  getProjectTeams,
  setProjectTeams,
  checkMissingDemos,
  offerRescan = async () => false,
  getReviewSettings = () => undefined,
  setReviewSettings = () => {},
  onProjectFile = () => {},
  offerConvert = async () => null,
  onProjectRenamed = () => {},
  refuseDuringBatch = () => false,
  refuseDuringScan = () => false,
  onStatusChange = () => {},
  getDemoGroups = () => undefined,
  setDemoGroups = () => {},
  offerCopies = async () => {},
  getKeptCopies = () => undefined,
  setKeptCopies = () => {},
  onSavedAs = async () => {},
}) {
  // The project session file last loaded or saved in this window, if any —
  // once set, "Save Session" writes straight back to it instead of asking
  // Save-As every time (matches Ctrl+S's behavior in every other app).
  let currentSessionPath = null;
  // What the open file said of itself (project_file.js): its format, and the
  // keys only a newer build knows, written back on save. Null for a project
  // that didn't come from a file.
  let openedFile = null;
  // True from opening a newer build's file until the first save says what
  // happens to its new settings.
  let newerNoticePending = false;
  // Counts markProjectDirty() calls, so a save can tell a change that landed
  // while it wrote from one it has in the file.
  let changeCount = 0;
  // True whenever project state (scanned demos, takeIndex, scanPaths) has
  // changed since the last successful save or load — gates the "unsaved
  // changes" prompt on window close. Cleared by saveProjectSession() and
  // Load Session; set by markProjectDirty() at every mutation site.
  let hasUnsavedChanges = false;
  // What a batch marked is settled once the file has it (batch_marks.js).
  watchProjectState(() => ({ changes: changeCount, saved: !hasUnsavedChanges }));
  // Counts noteOwnChange() calls, and how many of them the file has: Save
  // writes what Studio filled in by itself, and nothing asks about it.
  let ownChangeCount = 0;
  let ownChangesInFile = 0;
  // Counts the saves, loads and new sessions, so noteSaved can tell that the
  // file it noted is still the one the project was last the same as.
  let fileCount = 0;
  // Counts the projects that took the last one's place (a load, a new
  // session), so a save can tell that its project isn't the open one any more.
  let projectCount = 0;
  // textMark of the open file as this window last read or wrote it: another
  // one on disk is someone else's work (saveProjectFile).
  let knownMark = null;
  // "Opening the project…", then the search for its missing demos, on the
  // queue's line (#958).
  const openProgress = createProjectOpenProgress();

  /** Every highlight's durable uid across every currently-scanned demo — the
   *  "still exists" set pruneTakeIndex() checks the take index against on save. */
  function collectAllUids() {
    const uids = [];
    getDemos().forEach(demo => {
      // Those a rescan set aside too: their takes are theirs again once found.
      allHighlights(demo).forEach(streak => uids.push(streakUid(demo.path, streak)));
    });
    return uids;
  }

  // Whether saveProjectSession() would actually have something to write: a
  // non-empty queue is always savable, but so is an emptied one once a
  // session file exists to write it back to — clearing everything is a
  // real, meaningful change relative to that file, not a no-op.
  function hasSavableProject() {
    return getDemos().length > 0 || !!currentSessionPath;
  }

  // Whether closing, reloading, loading or starting a new session should ask
  // first. Gated on hasSavableProject() too, matching saveProjectSession()'s
  // own guard — without it, clearing a *fresh, never-saved* queue to empty
  // then closing would show the prompt but "Save & Close" would just hit the
  // "Nothing to save" toast and leave the modal stuck open. Emptying a queue
  // that *did* come from a loaded session is still real, savable work
  // (writes the now-empty project back), so that case still prompts.
  function needsSavePrompt() {
    return hasUnsavedChanges && hasSavableProject();
  }

  /** What to know of an open project a newer build saved, or ''. */
  function newerProjectNote() {
    if (!currentSessionPath || !isNewerProject(openedFile)) return '';
    return canSaveOver(openedFile) ? STRINGS.PROJECT_FILE.NEWER_TITLE : STRINGS.PROJECT_FILE.NEEDS_COPY_TITLE;
  }

  function updateSessionFileIndicator() {
    const el = document.querySelector('#session-file-indicator');
    if (!el) return;
    const dirtySuffix = hasUnsavedChanges ? ' • unsaved' : '';
    const newer = newerProjectNote();
    el.classList.toggle('newer-project', !!newer);
    if (newer) {
      el.textContent = `${fileNameOf(currentSessionPath)}${dirtySuffix} • ${STRINGS.PROJECT_FILE.MADE_WITH_NEWER}`;
      el.title = `${currentSessionPath}\n${newer}`;
    } else if (currentSessionPath) {
      const filename = fileNameOf(currentSessionPath) || currentSessionPath;
      el.textContent = filename + dirtySuffix;
      el.title = currentSessionPath;
    } else {
      el.textContent = STRINGS.NAV.NO_SESSION_LOADED + dirtySuffix;
      el.title = '';
    }
  }

  // Marks Capture Studio's project state as changed since the last save —
  // called at every mutation site for currentScannedDemos/takeIndex/
  // scanPaths. Gates the close-window "unsaved changes" prompt.
  function markProjectDirty() {
    changeCount += 1;
    hasUnsavedChanges = true;
    updateSessionFileIndicator();
  }

  /** For what Studio fills in by itself (how a demo from an older project
   *  ends, #1972): the user changed nothing, so it isn't a change to ask about
   *  on close, but Save must not answer that there is nothing to write. */
  function noteOwnChange() {
    ownChangeCount += 1;
  }

  /**
   * For a change that may undo itself (a scan whose demos are all left out,
   * #1963). Returns `takeBack(marks)`: puts back the saved state noted here
   * when `marks` markProjectDirty() calls, the caller's own, are the only ones
   * since. Anything else marked, saved, loaded or started meanwhile leaves
   * the project as it is.
   */
  function noteSaved() {
    const wasSaved = !hasUnsavedChanges;
    const [changes, files] = [changeCount, fileCount];
    return (marks) => {
      if (!wasSaved || fileCount !== files || changeCount !== changes + marks) return;
      hasUnsavedChanges = false;
      updateSessionFileIndicator();
    };
  }

  // The project's record of its rendered videos (#1264): kept current as
  // renders finish, and filled from the take folders when a project opens.
  const projectRenders = createProjectRenders({ getTakeIndex, markDirty: markProjectDirty });
  projectRenders.startRecording();

  // Where this save writes. A project that needs a newer build to save over
  // it has only Save a copy, so a quiet save has nowhere to go and is refused:
  // null. Otherwise null is a cancelled dialog. Once a session's been loaded
  // or saved once in this window, it keeps writing back to that same file
  // instead of asking Save-As again. A first save is `.dodstudio`; a project
  // opened from `.json` keeps saving to that `.json` (#528,
  // project_file_type.js).
  async function saveTarget(quiet) {
    if (!canSaveOver(openedFile)) {
      if (quiet) {
        logFrontendEvent(projectNeedsCopyLine(currentSessionPath));
        return null;
      }
      return pickSaveFile(projectCopyDialogOptions(currentSessionPath));
    }
    return currentSessionPath || pickSaveFile(async () =>
      projectSaveDialogOptions(await defaultProjectsDir()));
  }

  // The first save in a newer format: the one-time summary, in the log
  // always and as a toast unless saving quietly. The take check reads the
  // disk, so it runs once the save is safely done.
  async function reportUpdate(filePath, takeIndex, backup, quiet) {
    const summary = await updateSummary(getDemos(), takeIndex);
    logFrontendEvent(projectUpdatedLine(filePath, summary, backup));
    if (!quiet) showToast(STRINGS.PROJECT_FILE.updatedToast(summary, backup), 'success', UPDATE_TOAST_MS);
  }

  // Writes `save` (snapshotToSave) to its file, and when that can't be done
  // offers Save a copy, since nothing else lets the user save elsewhere and the
  // work would stay stuck in memory. Resolves `{ filePath, backedUp }`, or null
  // when the copy is cancelled. A quiet save has nobody to ask: it throws.
  async function writeOrOfferCopy(save, quiet) {
    const { target, file, knownMark: known } = save;
    try {
      return { filePath: target, backedUp: await saveProjectFile(target, file, { knownMark: known }) };
    } catch (err) {
      if (quiet || !(err instanceof ProjectFileError)) throw err;
      logFrontendEvent(projectFailedLine('save the project', target, err.message));
      showToast(err.message, 'error', UPDATE_TOAST_MS);
      const copy = await pickSaveFile(projectCopyDialogOptions(target));
      if (!copy) return null;
      return { filePath: copy, backedUp: await saveProjectFile(copy, file) };
    }
  }

  // Studio's own quiet saves that have not ended yet (snapshotToSave).
  const quietSaves = new Set();

  // Save Project Session — also called from the Clear All modal's "Save
  // Session First" action, so it lives here as a plain function rather than
  // only inline in the button's click handler. Returns whether it actually
  // wrote a file (false on "nothing to save" or a cancelled Save-As dialog).
  // `quiet`: no toasts and no move to the top of Open Recent, for Rescan
  // Recent Sessions saving each one in turn (#938).
  async function saveProjectSession({ quiet = false } = {}) {
    if (!hasSavableProject()) {
      if (!quiet) showToast(STRINGS.MAIN.NOTHING_TO_SAVE, 'info');
      return false;
    }
    // Already matches what's on disk — skip the write and the misleading
    // "saved" toast, but still report success so callers that gate on the
    // return value (Clear All's Save-First, the close-window prompt) treat
    // this the same as an actual save rather than a failure.
    if (!hasUnsavedChanges && ownChangesInFile === ownChangeCount) {
      if (!quiet) showToast(STRINGS.MAIN.ALREADY_SAVED, 'info');
      return true;
    }
    const project = projectCount;
    let target = currentSessionPath;
    try {
      target = await saveTarget(quiet);
      if (!target) return false;
      if (projectCount !== project) throw new Error('another one was opened while the Save dialog was up');
      const save = snapshotToSave(target);
      if (quiet) quietSaves.add(save);
      return await writeSession(save, quiet).finally(() => quietSaves.delete(save));
    } catch (err) {
      console.error("Save project error:", err);
      logFrontendEvent(projectFailedLine('save the project', target, err));
      if (!quiet) showToast(err instanceof ProjectFileError ? err.message : STRINGS.MAIN.SAVE_PROJECT_ERROR, 'error');
      return false;
    }
  }

  /** What a save writes: the project as it is now. */
  function projectAsSaved(prunedTakes) {
    // No HLAE or hl.exe path: those are this PC's settings, not the
    // project's, and a project carrying them switched them on every open.
    return buildProjectFile({
      // The folders this project's demos are in, not the app-wide pinned
      // list (that is every folder ever added, nothing to do with the
      // project). Read back only to look for demos that have moved (#21).
      scanPaths: projectFolders(getDemos()),
      demos: getDemos(),
      // Pruned against what's actually still scanned so the index
      // doesn't accumulate uids for demos removed from the project.
      takeIndex: prunedTakes,
      // How each take was captured (#439), beside the index so a build
      // from before it still reads takeIndex as bare uid lists.
      takeCaptures: capturesToSave(prunedTakes),
      // Every video rendered for the project (#1264), beside the index
      // for the same reason; left out until the first render.
      takeRenders: rendersToSave(prunedTakes),
      teams: getProjectTeams(),
      // Whose highlights an HLTV demo's review plays (#828).
      review: getReviewSettings(),
      // Which split halves to keep as one (#1646); left out when none.
      demoGroups: getDemoGroups(),
      // Copies of other demos the user chose to keep (#1963); left out when none.
      keptCopies: getKeptCopies(),
      // Kept for older-file/older-version compatibility — nothing on the
      // reading side branches on it any more (Quick-Clip mode is gone).
      mode: 'workspace'
    }, openedFile);
  }

  /** The project as it is when its save is asked for. The write can wait
   *  behind another one, or take minutes on a slow drive, and the queue may be
   *  cleared or replaced by then: nothing is read from the project again. */
  function snapshotToSave(target) {
    const takes = pruneTakeIndex(getTakeIndex(), collectAllUids());
    return {
      target,
      project: projectCount,
      pathBefore: currentSessionPath,
      knownMark: target === currentSessionPath ? knownMark : null,
      changes: changeCount,
      ownChanges: ownChangeCount,
      demoCount: getDemos().length,
      takes,
      file: projectAsSaved(takes),
    };
  }

  // Writes `save` (snapshotToSave). Another project can take its place while a
  // slow drive writes: then nothing of this save may reach the new one, whose
  // next save would go over this one's file.
  async function writeSession(save, quiet) {
    const written = await writeOrOfferCopy(save, quiet);
    if (!written) return false;
    const { filePath, backedUp } = written;
    const { pathBefore, demoCount } = save;
    if (backedUp?.otherVersion) showToast(STRINGS.PROJECT_FILE.otherVersionToast(backedUp.backup), 'warning', UPDATE_TOAST_MS);
    if (projectCount !== save.project) {
      logFrontendEvent(projectSavedBehindLine(filePath, demoCount));
      if (!quiet) showToast(STRINGS.MAIN.projectSavedToast(filePath), 'success');
      // A new file, so Open Recent is where the user can find it again.
      if (!quiet && filePath !== pathBefore) onProjectFile(filePath);
      return true;
    }
    currentSessionPath = filePath;
    knownMark = textMark(save.file.json);
    // A mark that landed during the write isn't in the file.
    hasUnsavedChanges = changeCount !== save.changes;
    projectSavedWith(save.changes);
    ownChangesInFile = save.ownChanges;
    fileCount += 1;
    updateSessionFileIndicator();
    logFrontendEvent(projectSavedLine(filePath, demoCount));
    // Waited for: a close asks to save last, and a batch left running then
    // is marked in the file it knows of.
    if (filePath !== pathBefore) await onSavedAs(filePath);
    if (!quiet) {
      showToast(STRINGS.MAIN.projectSavedToast(filePath), 'success');
      if (newerNoticePending) showToast(STRINGS.PROJECT_FILE.NEWER_SAVED_TOAST, 'info', UPDATE_TOAST_MS);
      newerNoticePending = false;
      onProjectFile(filePath);
    }
    // The save is done: a failed summary mustn't report it as failed.
    if (backedUp && backedUp.fromSchema < save.file.schema) {
      await reportUpdate(filePath, save.takes, backedUp.backup, quiet)
        .catch((err) => logFrontendEvent(projectFailedLine('summarise the update of', filePath, err)));
    }
    return true;
  }

  document.querySelector('#save-project-btn')?.addEventListener('click', () => saveProjectSession());

  /** Whether something running holds this project open: a capture batch
   *  (batch_guard.js), or a queued demo's Split or Repair, which would scan
   *  what it wrote into the next project and carry this one's work onto it
   *  (#2262, queue_demo_jobs.js). A scan does the same with the demos it
   *  reads. The one that holds it says so with a toast; true means stop. */
  function refuseReplace() {
    return refuseDuringBatch() || refuseWhileDemosComeIn();
  }

  /** The part of refuseReplace() that can start while a question or a dialog
   *  is up, so it is asked again after one. */
  function refuseWhileDemosComeIn() {
    return refuseDuringDemoJobs() || refuseDuringScan();
  }

  // Loading replaces currentScannedDemos/takeIndex wholesale — same
  // data-loss risk as closing the window, so it gets the same prompt
  // before that happens, reusing the same modal. False on Cancel; 'save'
  // already wrote the file inside the modal's Save button handler, and
  // 'discard' loads over it either way.
  async function confirmReplaceProject() {
    if (refuseReplace()) return false;
    if (!needsSavePrompt()) return true;
    if (!(await requestUnsavedChangesConfirmation())) return false;
    // Split all or Repair all may have started a job while the prompt was up.
    return !refuseWhileDemosComeIn();
  }

  /** confirmReplaceProject() again once the next project's file is read: a
   *  slow drive leaves time to start a scan, or to edit the project that is
   *  still open. `changesBefore` is changeCount when the read began, so what
   *  the user was asked about then is not asked about twice; nor is a change
   *  of Studio's own that it is saving (saveIfOnlyChange): the user made none.
   *  A save the user asked for can still fail, so its change is asked about. */
  async function mayStillReplace(changesBefore) {
    const isOwn = [...quietSaves].some((save) => save.project === projectCount && save.changes === changeCount);
    if (changeCount === changesBefore || isOwn) return !refuseReplace();
    return confirmReplaceProject();
  }

  /** The file at `path`: `{ opened, mark }`, openProjectText's answer and the
   *  textMark of the text, or null when the open project stays after all (mayStillReplace, with `askAgain`).
   *  Read after this window's saves of that very file, and again when one was
   *  asked for during the read: the project would open as it was before it. */
  async function readToOpen(path, askAgain) {
    for (;;) {
      const changesBefore = changeCount;
      await savesEnded(path);
      const saves = savesAsked(path);
      const text = await readProjectFile(path);
      const opened = openProjectText(text);
      // Before anything of the open project is replaced: a file that can't be
      // applied whole would leave its demos on screen with this file's name,
      // and the next save would put them in it.
      if (!isProjectData(opened.data)) throw new ProjectFileError(STRINGS.PROJECT_FILE.notAProject(fileNameOf(path)));
      if (askAgain && !(await mayStillReplace(changesBefore))) return null;
      if (savesAsked(path) === saves) return { opened, mark: textMark(text) };
    }
  }

  // Set from Load Session's click or Open Recent until the unsaved-changes
  // prompt and the dialog are done, so a second Ctrl+O in that wait stacks
  // no second prompt or dialog. Cleared before the load itself, which can
  // run a rescan for minutes and shows its own progress (#958).
  let choosing = false;
  const loadProjectBtn = document.querySelector('#load-project-btn');

  // Load Project Session. The button is disabled until the dialog returns;
  // pickPath shows the wait while it comes, the projects folder lookup
  // included.
  loadProjectBtn?.addEventListener('click', async () => {
    if (choosing) return;
    choosing = true;
    loadProjectBtn.disabled = true;
    let selected = null;
    try {
      if (!(await confirmReplaceProject())) return;
      selected = await pickPath({
        field: 'project.open',
        current: currentSessionPath,
        fallback: () => defaultProjectsDir(),
        multiple: false,
        filters: PROJECT_OPEN_FILTERS,
      });
    } catch (err) {
      console.error("Load project error:", err);
      showToast(STRINGS.MAIN.LOAD_PROJECT_ERROR, 'error');
      return;
    } finally {
      choosing = false;
      loadProjectBtn.disabled = false;
    }
    // Asked again: Split all or Repair all may have started a job while the
    // dialog was up.
    if (selected && !refuseWhileDemosComeIn()) await loadProjectFile(selected, { askAgain: true });
  });

  /** Opens the project at `path` as Load Session would once its file is
   *  picked, unsaved-changes prompt first (File → Open Recent, #935).
   *  Resolves whether it opened; false while Load Session's prompt or
   *  dialog is up. */
  async function openProject(path) {
    if (choosing) return false;
    choosing = true;
    let confirmed;
    try {
      confirmed = await confirmReplaceProject();
    } finally {
      choosing = false;
    }
    return confirmed ? loadProjectFile(path, { askAgain: true }) : false;
  }

  // The renders the take folders hold that the project doesn't (#1264): their
  // highlights become Rendered, and when they are the only change since the
  // open, they're saved with it, so a project opens saved instead of asking
  // about changes nobody made (#1345). Any other change since the open (a
  // relocated demo, an edit made meanwhile) leaves it all unsaved: those are
  // the user's to save. A quiet open (Rescan Recent Sessions) saves itself.
  async function pickUpRendersOnOpen(path, quiet) {
    let marked = 0;
    const { result, saved } = await saveIfOnlyChange(async () => {
      const found = await projectRenders.pickUpTakeFolderRenders();
      if (found.added === 0 || currentSessionPath !== path) return found;
      marked = markTakesRendered(getTakeIndex(), found.takeKeys, getDemos());
      if (marked > 0) onStatusChange();
      return found;
    }, {
      // Asked after the read: the project may have been renamed or replaced
      // meanwhile (Switch to .dodstudio, #528), and with nothing found the
      // one mark since the open is someone else's.
      madeChange: (found) => !quiet && found.added > 0 && currentSessionPath === path,
    });
    if (saved) logFrontendEvent(rendersSavedOnOpenLine(path, result.added, marked));
  }

  /**
   * Runs `change`, which marks the project unsaved at most once, and saves
   * quietly when that mark is the only change since before it ran: work
   * Studio did by itself (renders found on open, #1345; a batch caught up on,
   * #1344) shouldn't leave the user a save prompt for changes they never
   * made. Anything else unsaved means the project holds the user's edits too,
   * and those stay theirs to save. `madeChange(result)`, asked once `change`
   * has finished, says whether it marked anything: when it didn't, the one
   * mark counted is someone else's (an edit made while it awaited), so
   * nothing is saved. Resolves `{ result, saved }`.
   */
  // One at a time: two of these running together each count the other's mark
  // as someone else's edit, and neither saves (#1984).
  let autoChangeQueue = Promise.resolve();

  function saveIfOnlyChange(change, options) {
    const run = autoChangeQueue.then(() => saveIfOnlyChangeNow(change, options));
    autoChangeQueue = run.catch(() => {}); // the caller gets the rejection; the queue only waits for the end
    return run;
  }

  async function saveIfOnlyChangeNow(change, { madeChange = () => true } = {}) {
    const cleanBefore = !hasUnsavedChanges;
    const changesBefore = changeCount;
    const result = await change();
    const onlyChange = cleanBefore && changeCount === changesBefore + 1;
    const saved = onlyChange && madeChange(result) && !!currentSessionPath && await saveProjectSession({ quiet: true });
    return { result, saved: !!saved };
  }

  // How many opens are under way, every question an open asks included.
  let opensRunning = 0;
  // How many project files are being read, each until its demos are the
  // queue: a second one can be opened while a slow drive reads the first.
  let filesLoading = 0;

  // openProjectFile, counted for isOpening(). The list of moved demos is about
  // the project being replaced, so it closes first (#1964).
  async function loadProjectFile(...args) {
    opensRunning += 1;
    closeMovedDemosDialog();
    try {
      return await openProjectFile(...args);
    } finally {
      opensRunning -= 1;
    }
  }

  /** What a saved project's highlights need before they are listed. */
  function refreshSavedHighlights(demos) {
    // timeline_string is a derived field, saved as a convenience
    // snapshot rather than the source of truth — recompute it from
    // each streak's raw kills on every load so a display-only fix
    // (e.g. a weapon-name-resolution bug) shows correctly for
    // sessions saved before the fix, instead of replaying whatever
    // text got baked in at save time.
    demos.forEach(demo => (demo.streaks || []).forEach(updateStreakVisuals));
    // A project saved before #573 holds other players' highlights
    // the list never showed; a new scan lists the recorder's alone.
    demos.forEach(dropOtherPlayersSavedStreaks);
  }

  // Reads and applies a project file: the half of Load Session after the
  // picker. Resolves whether it loaded. `quiet`, for Rescan Recent Sessions
  // working through each one (#938): no toasts, no move to the top of Open
  // Recent, no missing-demo search and no rescan offer (it rescans them
  // itself). `rescanOffer: false` leaves out only the offer. `askAgain`, for an
  // open the user asked for: mayStillReplace() once the file is read.
  async function openProjectFile(selected, { quiet = false, rescanOffer = !quiet, askAgain = false } = {}) {
    openProgress.opening();
    let loading = true;
    filesLoading += 1;
    const loaded = () => { if (loading) filesLoading -= 1; loading = false; };
    try {
      const read = await readToOpen(selected, askAgain);
      if (!read) return false;
      const { opened } = read;
      const { data } = opened;
      refreshSavedHighlights(data.demos);
      // Tolerant: a 0.10.0 project file has no takeIndex at all — load
      // as empty rather than reject the file. Auto-Rendered just won't
      // retroactively apply to takes captured before this existed.
      const takeIndex = data.takeIndex || {};
      attachCaptures(takeIndex, data.takeCaptures);
      attachRenders(takeIndex, data.takeRenders);
      // Tolerant the same way: a project saved before the Teams list
      // (#445) has no `teams`, and loads with none named or merged.
      const teams = normalizeProjectTeams(data.teams);
      openedFile = opened;
      knownMark = read.mark;
      projectCount += 1;
      projectLeft();
      newerNoticePending = isNewerProject(opened);
      if (newerNoticePending) logFrontendEvent(projectNewerLine(selected, opened.schema, Object.keys(opened.unknownKeys).length));
      currentSessionPath = selected;
      hasUnsavedChanges = false;
      ownChangesInFile = ownChangeCount;
      fileCount += 1;
      updateSessionFileIndicator();
      if (!quiet) onProjectFile(selected);
      // Load Session is reachable from any tab (#122) — jump to Studio
      // so the loaded project is actually visible, same cross-tab-jump
      // pattern as detail_pane.js's "View Match Telemetry" button.
      switchNavTab('workspace');
      clearCheckedPaths();
      // An older project's hlaePath / hlPath are ignored: Settings own
      // those paths, and applying them here silently switched the game
      // install (a PRE project opened on a POST setup).
      setTakeIndex(takeIndex);
      setProjectTeams(teams);
      // A project saved before #828 has no `review`: the HLTV box goes
      // back to its default, nobody picked.
      setReviewSettings(data.review);
      // A project saved before #1646 has no `demoGroups`: nothing decided.
      setDemoGroups(data.demoGroups);
      setKeptCopies(data.keptCopies);
      // Before the demos load: the grouping they start takes the line.
      openProgress.opened(STRINGS.MAIN.projectOpenedLine(data.demos.length));
      logFrontendEvent(projectOpenedLine(selected, data.demos.length));
      loadDemos(data.demos);
      loaded();
      if (!quiet) {
        showToast(STRINGS.MAIN.loadedDemosToast(data.demos.length), 'success');
        const onSearch = openProgress.searching();
        await checkMissingDemos(selected, data.scanPaths || [], { onSearch, onSearched: () => openProgress.searched() });
        openProgress.searched();
      }
      // After the missing check: a demo it relocates can be rescanned,
      // one still missing can't.
      if (rescanOffer) await offerRescan();
      // After both: copies are told by a current scan, and one whose file
      // is missing stands in for nothing.
      if (!quiet) await offerCopies();
      refreshTeamsPane();
      // In the background: the project is usable while the take folders answer.
      pickUpRendersOnOpen(selected, quiet)
        .catch((err) => console.error('Picking up the take folders\' renders failed:', err));
    } catch (err) {
      console.error("Load project error:", err);
      logFrontendEvent(projectFailedLine('open the project', selected, err));
      if (!quiet) showToast(err instanceof ProjectFileError ? err.message : STRINGS.MAIN.LOAD_PROJECT_ERROR, 'error');
      return false;
    } finally {
      loaded();
      openProgress.opened();
      openProgress.searched();
    }
    // Not for a quiet open (Rescan Recent Sessions, #1663): the question would
    // stop the batch, and a switch renames the session it is about to save.
    // The session reopened at the end still asks.
    // Nor once another project was opened while this one's questions were up:
    // the switch would point that one's saves at this file.
    if (!quiet && currentSessionPath === selected) await switchToDodstudio(selected);
    return true;
  }

  // Last, once the load and every prompt it brings (missing demos, the
  // rescan offer) are done: the one-time offer to switch a `.json` project
  // to `.dodstudio` (#528, project_convert.js). Changes made since the load
  // (a relocated demo, a rescan) are saved into the renamed file.
  async function switchToDodstudio(path) {
    const renamed = await offerConvert(path);
    if (!renamed) return;
    currentSessionPath = renamed;
    updateSessionFileIndicator();
    onProjectRenamed(path, renamed);
    await onSavedAs(renamed);
    if (hasUnsavedChanges) await saveProjectSession();
  }

  // New Session (#122/#149) — resets to the same blank state the app starts
  // in: no session file, no demos, no take index. Reuses main.js's
  // replaceScannedDemos for the demo-queue reset — same as Clear All — then
  // overrides the dirty flag it sets, since a brand new untitled session has
  // nothing to prompt about saving. `quiet`: no toast, no tab switch and no
  // unsaved-changes prompt, for Rescan Recent Sessions putting back the blank
  // queue it started from (#938): it asked before it began, and what's open
  // now is a session it chose not to save.
  async function newSession({ quiet = false } = {}) {
    if (!quiet && refuseReplace()) return;
    if (!quiet && needsSavePrompt()) {
      const outcome = await requestUnsavedChangesConfirmation();
      if (!outcome) return; // Cancel — abort, keep current state
      // Split all or Repair all may have started a job while the prompt was up.
      if (refuseWhileDemosComeIn()) return;
    }
    closeMovedDemosDialog();
    replaceDemos([]);
    projectCount += 1;
    projectLeft();
    currentSessionPath = null;
    openedFile = null;
    knownMark = null;
    newerNoticePending = false;
    setTakeIndex({});
    setProjectTeams(emptyProjectTeams());
    setReviewSettings(null);
    setDemoGroups(null);
    setKeptCopies(null);
    refreshTeamsPane();
    hasUnsavedChanges = false;
    ownChangesInFile = ownChangeCount;
    fileCount += 1;
    updateSessionFileIndicator();
    if (quiet) return;
    logFrontendEvent(NEW_SESSION_LINE);
    switchNavTab('workspace');
    showToast(STRINGS.MAIN.NEW_SESSION_TOAST, 'success');
  }

  document.querySelector('#new-session-btn')?.addEventListener('click', () => newSession());

  // Unsaved-changes prompt, shown by the window close handler whenever
  // hasUnsavedChanges is set. Same Promise-resolution shape as main.js's
  // tracked-work modal, but its own two-way branch ('save'/'discard') since
  // closing is a binary "keep the work or don't" rather than a "confirm a
  // removal."
  let pendingUnsavedChangesResolve = null;
  let promptCloses = false; // whether the open prompt guards closing Studio
  const unsavedChangesModal = document.querySelector('#unsaved-changes-modal');

  // The line saying what Save would do: the loaded project file, a copy of
  // it when this build can't save over it, or that there is no project yet.
  function saveTargetLine() {
    return unsavedTargetLine(currentSessionPath, { needsCopy: !canSaveOver(openedFile) });
  }

  // `closing`: the prompt guards closing Studio, so it says "Close"; for every
  // other caller it says "Save" / "Don't Save". A request made while a prompt
  // is open answers the first as Cancel, so its caller is not left waiting.
  function requestUnsavedChangesConfirmation({ closing = false } = {}) {
    if (pendingUnsavedChangesResolve) logFrontendEvent(STRINGS.UNSAVED_CHANGES_MODAL.DROPPED_LOG);
    pendingUnsavedChangesResolve?.(false);
    promptCloses = closing;
    if (unsavedChangesModal) {
      fillUnsavedPrompt({ closing, projectPath: currentSessionPath, needsCopy: !canSaveOver(openedFile) });
      drawOverQuestion(unsavedChangesModal);
      unsavedChangesModal.style.display = 'flex';
    }
    // Before the focus moves, which runs the left field's change handler.
    const answer = new Promise(resolve => { pendingUnsavedChangesResolve = resolve; });
    takeDialogFocus(unsavedChangesModal);
    return answer;
  }

  function closeUnsavedPrompt(outcome) {
    unsavedChangesModal.style.display = 'none';
    const resolve = pendingUnsavedChangesResolve;
    pendingUnsavedChangesResolve = null;
    returnDialogFocus(unsavedChangesModal);
    resolve?.(outcome);
  }

  if (unsavedChangesModal) {
    document.querySelector('#unsaved-changes-cancel-btn')?.addEventListener('click', () => closeUnsavedPrompt(false));
    document.querySelector('#unsaved-changes-discard-btn')?.addEventListener('click', async () => {
      if (promptCloses) await projectLeft(); // noted before Studio is gone
      closeUnsavedPrompt('discard');
    });
    document.querySelector('#unsaved-changes-save-btn')?.addEventListener('click', async () => {
      const saved = await saveProjectSession();
      if (!saved) return; // Save-As cancelled/failed — leave the modal open
      closeUnsavedPrompt('save');
    });
  }

  return {
    markProjectDirty,
    noteSaved,
    noteOwnChange,
    saveProjectSession,
    needsSavePrompt,
    newerProjectNote,
    requestUnsavedChangesConfirmation,
    saveTargetLine,
    openProject,
    confirmReplaceProject,
    loadProjectFile,
    newSession,
    /** The open session's file, or null when none is. */
    currentPath: () => currentSessionPath,
    /** Whether a project is being opened, up to its last question's answer. */
    isOpening: () => opensRunning > 0,
    /** Whether the project being opened is not the queue yet. */
    isLoading: () => filesLoading > 0,
    saveIfOnlyChange,
  };
}
