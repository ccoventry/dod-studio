import { configurePickPath } from './pick_path.js';
import { getSettings, openActivityLog, builtinCommandProfiles } from './ipc_bridge.js';
import { createQueueSplit } from './queue_split.js';
import { renderMasterList, initMasterPane, setRepairDemoHandlers, setAddPiecesHandler, setSameHighlights, removeQueuedDemo } from './master_pane.js';
import { startDemoContextMenu } from './demo_context_menu.js';
import { resetMapWarnings, keepMapWarningsFor, renameMapWarningPath } from './map_warnings.js';
import { initRollFloors } from './roll_floors.js';

import { renderDetailView, initDetailPane, shownDemos, updateStreakVisuals } from './detail_pane.js';
import { startAfterDamage } from './after_damage_rows.js';
import { createDetailDamageWarning, setDetailDamageWarning } from './detail_damage_warning.js';
import { initCaptureUI, getCommandsState, hydrateCommandsState, applyCommandsState, refreshLaunchGuard, refreshInitCommandWarnings, startCaptureFromOffer, isCaptureStarting, configCheckRequest } from './capture_pane.js';
import { createBatchGuard } from './batch_guard.js';
import { createBatchCatchUp, isBatchStillRunningInGame, isCatchUpMarking, isCatchUpPending } from './batch_catch_up.js';
import { initRenderUI, checkRenderRecoveryOnStartup, finishedRenderOutputs } from './render_pane.js';
import { initFinishClips } from './finish_clips.js';
import { createObsCaptureTest } from './obs_capture_test.js';
import { createWatchInGame } from './watch_in_game.js';
import { initTakeCleanup } from './take_cleanup.js';
import { startLastBatchDeletes } from './batch_results.js';
import { initRenderWhileCapturing } from './render_while_capturing.js';
import { initAuditorPane } from './auditor_pane.js';
import { initAuditorTabs } from './auditor_tabs.js';
import { initSplitPane } from './split_pane.js';
import { createRepairPane } from './repair_pane.js';
import { createP47ConvertPane } from './p47_convert_pane.js';
import { createQueueRepair } from './queue_repair.js';
import { initCombineClips } from './combine_clips.js';
import { initDemoRenamePane } from './demo_rename_ui.js';
import { initThemedConfirm } from './themed_confirm.js';
import { startOpenFromExplorer } from './open_from_explorer.js';
import { initHdPane } from './hd_pane.js';
import { initBlenderPane } from './blender_pane.js';
import { initOverviewsPane } from './overviews_pane.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { emptyProjectTeams } from './project_teams.js';
import { initTeamsPane } from './teams_pane.js';
import { getCheckedDemoPaths, setCheckedDemoPaths, clearCheckedPaths, renameDemoPath, listedStreaks, getShownPaths, inQueueOrder, getQueueRecorders, queueRecorderOf } from './master_pane.js';
import { initErrorReporter } from './error_reporter.js';
import { applyStaticStrings } from './apply_strings.js';
import { initInfoTooltips } from './info_tooltip.js';
import { initOsNotifications, updateNotificationSettings } from './os_notifications.js';
import { initUpdater } from './updater_pane.js';
import { startWhatsNew } from './whats_new.js';
import { startHelpLinks } from './help_links.js';
import { startProblemReport } from './report_problem.js';
import { startCrashNotice } from './crash_notice.js';
import { initAppMenu } from './app_menu.js';
import { initClipNameSettings, getClipNameTemplate, refreshClipNamePreview } from './clip_name_ui.js';
import { clipNamesForTakes, maxNameLength } from './clip_name.js';
import { initCommandProfiles, setCommandProfiles } from './command_profiles_ui.js';
import { renderCaptureSummary } from './capture_summary_ui.js';
import { initRenderPresets } from './render_presets_ui.js';
import { createFolderPools } from './folder_pools.js';
import { readScanWorkers, startScanWorkers } from './scan_workers.js';
import { createDemoFolders } from './demo_folders.js';
import { createLayoutSplits } from './layout_splits.js';
import { startNavTabs } from './nav_tabs.js';
import { startNewUi } from './new_ui_switch.js';
import { startCloseGuard } from './close_guard.js';
import { readHlPath, startHlPathWatch } from './hl_path_watch.js';
import { renderQueueFooter } from './queue_footer.js';
import { startAppShortcuts } from './app_shortcuts.js';
import { createProjectDemos } from './project_demos.js';
import { createLocalCopies } from './local_copies.js';
import { createMissingDemos } from './missing_demos.js';
import { createReviewMissingDemos } from './review_missing_demos.js';
import { createQueueState } from './queue_state.js';
import { createQueueScan } from './queue_scan.js';
import { startFindByPlayer } from './find_by_player.js';
import { createProjectRescan } from './project_rescan.js';
import { createRescanRecent, isRescanRecentRunning } from './rescan_recent.js';
import { createQueueMatchGroups } from './queue_match_groups.js';
import { createDemoGroups } from './demo_groups.js';
import { createQueueAttention } from './queue_attention.js';
import { createQueueGroupBy, isGroupedByMatch } from './queue_group_by.js';
import { createQueueSortBy } from './queue_sort_by.js';
import { createProjectSession } from './project_session.js';
import { startProjectSettings } from './project_settings.js';
import { createRecentProjects } from './recent_projects.js';
import { createProjectConvert } from './project_convert.js';
import { createSettingsSync, applySettingsToForm } from './settings_sync.js';
import { checkObsOrphanOnStartup, currentCaptureMode, applyCaptureModeUI, refreshHlaeFfmpegStatus, initConfigWiring } from './config_wiring.js';
import { createQueueActions } from './queue_actions.js';
import { initReviewMode } from './review_mode.js';
import { startReviewFromGame } from './review_from_game.js';
import { startDamagedDemoToasts } from './damaged_demo_toast.js';
import { startUnreadSettingsNotice } from './settings_unread_notice.js';
import { startHintsNotice } from './hints_notice.js';
import { createSettingValues } from './setting_values.js';
import { createReviewLibrary } from './review_library.js';
import { createQueueSameHighlights } from './queue_same_highlights.js';
import { createQueueCoveredDemos } from './queue_covered_demos.js';
import { createOutsideCopies } from './outside_copies.js';
import { createHltvPicker } from './review_hltv_picker.js';
import { createSetup } from './setup_wiring.js';
import { offerPinnedReview } from './pinned_review.js';
import { createDemoDrop } from './demo_drop.js';
import { createPlayersUi } from './players_ui.js';
import { getGameFolder } from './game_folder_ui.js';

// Registered at module load, before DOMContentLoaded, so it catches errors
// from the earliest moment, not only once the app's own init gets to it.
initErrorReporter();

window.addEventListener("DOMContentLoaded", async () => {
  // Applies every [data-str]/[data-str-title]/[data-str-placeholder]/
  // [data-str-aria-label] element's text/attribute from STRINGS before any
  // other DOM-dependent init runs below.
  applyStaticStrings();
  initInfoTooltips();

  // Not awaited: the permission prompt (first run only) shouldn't block the
  // rest of startup, and every call site in os_notifications.js already
  // no-ops silently until permission is granted.
  initOsNotifications();

  // Pinned folders (Capture Studio's scan paths), the Explorer's Recent tier
  // and its toggles: demo_folders.js.
  const demoFolders = createDemoFolders({ persist: () => persistAppSettings(), getGamePath: readHlPath });
  const layoutSplits = createLayoutSplits({ persist: () => persistAppSettings() });
  // Set when the loaded settings need writing back once: the saved pinned list
  // held single demo files (older builds), or the file had no PC id (#1085).
  let settingsNeedSave = false;
  // The queue's list and selection, and the rules that change them: queue_state.js.
  // The pieces it draws with are declared further down this scope, so they are
  // reached through closures.
  const queue = createQueueState({
    renderList: (demos, idx, onSelect) => renderMasterList(demos, idx, onSelect),
    renderDetail: (demo, idx) => renderDetailView(demo, idx),
    clearChecked: clearCheckedPaths,
    resetMapWarnings, keepMapWarningsFor,
    updateFooter: (demos) => updateDemoFooter(demos),
    markDirty: () => markProjectDirty(),
    // Match and half per demo (#685), from the analyzer cache; declared
    // further down (queue_match_groups.js), reached through the closure.
    afterLoad: () => { regroupMatches(); reviewLibrary.noteLoaded(); sameHighlights.logChanges(); },
  });
  // The Setup window and the Highlights page's checklist (#599): setup_wiring.js,
  // created once everything it reads is wired, near the end of startup.
  let setup = null;
  let savedSetupDismissed = false;
  // take_key -> uid[]. Recorded by capture_pane.js when a batch verifies a
  // block on disk; resolved by render_pane.js when that take finishes
  // rendering, so status can auto-advance even after a restart or re-scan
  // replaced the original streak objects. Persisted in the project file.
  let takeIndex = {};
  // The Teams list's user-owned half (#445): display names and merges, keyed
  // on the detected tag (project_teams.js). Project state rather than demo
  // state, so a re-scan never touches it. Persisted in the project file.
  let projectTeams = emptyProjectTeams();
  // The Review box's HLTV pick (#828), kept in the project file.
  const hltvPick = createHltvPicker({
    getDemos: queue.getDemos,
    getProjectTeams: () => projectTeams,
    onChange: () => markProjectDirty(),
  });
  // Review marks kept outside the project, for demos a scan adds (#848).
  const reviewLibrary = createReviewLibrary({
    getDemos: queue.getDemos, hasProjectFile: () => !!projectSession.currentPath(), isQuiet: isRescanRecentRunning,
    onBroughtIn: (streaks) => { streaks.forEach(updateStreakVisuals); queue.refreshAfterRelocation(true); },
  });
  // Save / Load / New Session, the unsaved-changes prompt and the header's
  // session indicator: project_session.js. checkMissingDemos is declared
  // further down this scope, so it's reached through a closure.
  const batchGuard = createBatchGuard({ isStarting: isCaptureStarting });
  // One half split by reconnects, kept as a group in the project (#1646): demo_groups.js.
  const demoGroups = createDemoGroups({ getDemos: queue.getDemos, markDirty: () => markProjectDirty(), renderQueue: () => { queue.renderQueue(); queue.redrawSelected(); }, isQuiet: isRescanRecentRunning });
  const queueAttention = createQueueAttention({ getDemos: queue.getDemos, groups: demoGroups }); // the needs-attention bar and window (#2065)
  const projectSession = createProjectSession({
    getDemos: queue.getDemos,
    replaceDemos: (demos) => queue.replace(demos),
    loadDemos: (demos) => queue.load(demos),
    getTakeIndex: () => takeIndex,
    setTakeIndex: (index) => { takeIndex = index; },
    getProjectTeams: () => projectTeams,
    setProjectTeams: (teams) => { projectTeams = teams; },
    checkMissingDemos: (path, scanPaths, options) => checkMissingDemos(path, scanPaths, undefined, options),
    offerRescan: () => offerRescan(),
    getReviewSettings: () => hltvPick.getState(),
    setReviewSettings: (raw) => hltvPick.setState(raw),
    onProjectFile: (path) => recentProjects.remember(path),
    offerConvert: createProjectConvert({ persist: () => persistAppSettings() }).offerConvert,
    onProjectRenamed: (oldPath, newPath) => recentProjects.rename(oldPath, newPath),
    refuseDuringBatch: batchGuard.refuseDuringBatch,
    onStatusChange: () => { queue.renderQueue(); queue.redrawSelected(); },
    getDemoGroups: demoGroups.getState, setDemoGroups: (raw) => { demoGroups.setState(raw); queueAttention.reset(); },
    offerCopies: () => coveredDemos.offerOnOpen(), getKeptCopies: () => coveredDemos.getKept(), setKeptCopies: (raw) => coveredDemos.setKept(raw),
  });
  const { markProjectDirty: markSessionDirty, saveProjectSession, needsSavePrompt, requestUnsavedChangesConfirmation, openProject } = projectSession;
  // The same highlight in two copies of one recording (#1584): queue_same_highlights.js.
  const sameHighlights = createQueueSameHighlights({ getDemos: queue.getDemos });
  setSameHighlights(sameHighlights); // the Review column's counts
  const markProjectDirty = () => { markSessionDirty(); reviewLibrary.sync(); sameHighlights.logChanges(); }; // both see every change
  // Demos whose highlights are all in another copy in the project (#1963): queue_covered_demos.js.
  const coveredDemos = createQueueCoveredDemos({
    getDemos: queue.getDemos, replaceDemos: queue.replace, getTakeIndex: () => takeIndex, lookedUp: reviewLibrary.lookedUp, isBroughtIn: reviewLibrary.isBroughtIn,
    isHeld: () => batchGuard.isHeld() || isCatchUpPending() || reviewMode.isReviewing(), replaceInGroup: demoGroups.replacePart, openDemo: queue.open,
    checkedRows: { get: getCheckedDemoPaths, set: (paths) => { setCheckedDemoPaths(paths); queue.renderQueue(); } },
    onMoved: (streaks) => streaks.forEach(updateStreakVisuals), redrawDemos: (changed) => queue.redrawDemos(changed, shownDemos()), regroupMatches: () => regroupMatches(),
    markDirty: () => markProjectDirty(), saveIfOnlyChange: projectSession.saveIfOnlyChange, outside: createOutsideCopies({ getDemos: queue.getDemos }), scan: (paths, opts) => triggerAutoScan(paths, opts),
  });
  // File → Open Recent (#935), saved in the settings file.
  const recentProjects = createRecentProjects({ openProject, persistAppSettings: () => persistAppSettings(), heldReason: batchGuard.heldReason });

  // Initialize modular UI panes
  initThemedConfirm();
  initAuditorPane({ getDemos: queue.getDemos, onSettingsChange: () => persistAppSettings() });
  initAuditorTabs();
  initSplitPane();
  createRepairPane(); // Damaged Demos (#15)
  createP47ConvertPane(); // its old protocol-47 demos (#1553)
  initDemoRenamePane({
    projectTeams: () => projectTeams,
    onChange: () => persistAppSettings(),
  });
  initHdPane({ getInitCommands: () => configCheckRequest().initCommands });
  initBlenderPane();
  initOverviewsPane();
  initTeamsPane({
    getDemos: queue.getDemos,
    getProjectTeams: () => projectTeams,
    onChange: () => {
      markProjectDirty();
      // A renamed or merged team changes the clip names shown (#445).
      queue.redrawSelected();
      refreshClipNamePreview();
    },
    // triggerAutoScan is declared further down (queue_scan.js).
    onReadMissing: (paths) => triggerAutoScan(paths),
  });

  // Capture Locations (also Render Studio's scan input) and Export Drives: folder_pools.js.
  const folderPools = createFolderPools({
    getDemos: queue.getDemos,
    persist: () => persistAppSettings(),
    refreshSetup: () => setup?.refresh(),
  });
  startScanWorkers({ persist: () => persistAppSettings() });

  // Saving the settings file from the form: settings_sync.js.
  const { persistAppSettings, settingsLoadFailed, settingsFillFailed } = createSettingsSync({
    getState: () => ({
      ...demoFolders.settingsState(),
      ...layoutSplits.settingsState(),
      recentProjects: recentProjects.list(),
      targetDrives: folderPools.targetDrives(),
      renderExportDirs: folderPools.renderExportDirs(),
      scanWorkers: readScanWorkers(),
      // Read from the file until setup_wiring.js exists, so a save made
      // earlier in startup keeps it.
      setupDismissed: setup ? setup.isDismissed() : savedSetupDismissed,
    }),
    currentCaptureMode,
  });
  // Where each Browse dialog starts (#936): the game paths, and saving a
  // newly remembered folder.
  configurePickPath({
    getContext: () => ({ hlPath: readHlPath(), gameFolder: getGameFolder() }),
    persist: () => persistAppSettings(),
  });

  // Load persistent settings on startup
  let settings = null;
  try {
    settings = await getSettings().catch((err) => { settingsLoadFailed(); throw err; });
    if (settings) {
      updateNotificationSettings(settings);
      settingsNeedSave = applySettingsToForm(settings, { refreshHlaeFfmpegStatus, applyCaptureModeUI });
      settingsNeedSave = demoFolders.load(settings) || settingsNeedSave;
      layoutSplits.load(settings);
      recentProjects.load(settings.recent_projects);
      savedSetupDismissed = !!settings.setup_dismissed;
      folderPools.load(settings);
      hydrateCommandsState(settings.init_commands, settings.custom_commands);
      setCommandProfiles(settings.command_profiles, settings.command_profile_active,
        { builtins: await builtinCommandProfiles(), notice: settings.builtin_profile_notice });
      // Both halves of the question are now in the DOM: the game path, and the
      // commands that will run against whatever its configs set.
      refreshInitCommandWarnings();
      startProjectSettings(); // What older projects start from (#1085): Configuration as it is now, once.
    }
  } catch (err) {
    settingsFillFailed(err);
  }
  // Wires the Updates tab's buttons regardless of whether settings loaded —
  // only the startup auto-check itself is conditional on settings being
  // present. Not awaited: a background check shouldn't block startup.
  initUpdater(settings, persistAppSettings, batchGuard);
  startWhatsNew();
  startHelpLinks();
  startCrashNotice(startProblemReport());
  initAppMenu();
  if (settingsNeedSave) persistAppSettings();

  const viewLogsBtn = document.querySelector('#view-logs-btn');
  if (viewLogsBtn) {
    viewLogsBtn.addEventListener('click', () => openActivityLog());
  }

  // Missing, moved, changed and copied demos (#21): project_demos.js.
  const projectDemos = createProjectDemos({
    getDemos: queue.getDemos,
    getTakeIndex: () => takeIndex,
    getScanPaths: demoFolders.all,
    refreshQueue: queue.refreshAfterRelocation,
    scan: (paths, opts) => triggerAutoScan(paths, opts),
    removeDemo: (demo) => queue.replace(queue.getDemos().filter((d) => d !== demo)),
    renameDemoPath: (from, to) => { renameDemoPath(from, to); renameMapWarningPath(from, to); }, offerOthers: (moved) => offerOthers(moved), onRelocated: (moves) => followRelocated(moves),
  });
  const { checkMissingDemos, pickedDemosPresent, useFoundCopies, offerIdenticalCopies, locateDemoByHand } = projectDemos;
  // Files that go or come back while Studio is open, and Look again (#1964): missing_demos.js.
  const { ensurePresent: ensureDemoFiles, lookMissing, offerOthers } = createMissingDemos({
    getDemos: queue.getDemos, projectDemos, refreshQueue: queue.refreshAfterRelocation,
    regroup: () => regroupMatches({ parseMissing: false }), // a drive that is just back isn't read in full
    getProjectPath: projectSession.currentPath, isOpening: projectSession.isOpening,
    isHeld: () => batchGuard.isHeld() || isBatchStillRunningInGame(),
  });

  // Demos on Google Drive, copied to this PC before the game plays them (#1993): local_copies.js.
  const localCopies = createLocalCopies({ getDemos: queue.getDemos, useLocalCopies: projectDemos.useLocalCopies,
    getGame: () => ({ hlPath: readHlPath(), gameFolder: getGameFolder() }), persist: () => persistAppSettings(),
    isHeld: batchGuard.isHeld, isInUse: (path) => isCatchUpMarking() || reviewMode.isReviewOf(path) });

  // Demos that recorded more than one map (#217): queue_split.js.
  const { splitQueuedDemo, addSplitPieces, captureDemosReady } = createQueueSplit({
    getDemos: queue.getDemos,
    removeDemo: (demo) => queue.replace(queue.getDemos().filter((d) => d !== demo)),
    scan: (paths, opts) => scanFor(paths, opts),
    getTakeIndex: () => takeIndex,
    refreshQueue: () => queue.refreshAfterRelocation(true),
    pickedDemosPresent, replaceInGroup: demoGroups.replacePart,
  });
  setAddPiecesHandler(addSplitPieces); // Add its maps beside a row's "Already split" (#1735)

  // Demos damaged partway (#15): queue_repair.js; the row's buttons run it.
  const { repairQueuedDemo, rowHandlers: repairHandlers } = createQueueRepair({
    getDemos: queue.getDemos,
    removeDemo: (demo) => queue.replace(queue.getDemos().filter((d) => d !== demo)),
    scan: (paths, opts) => scanFor(paths, opts),
    getTakeIndex: () => takeIndex,
    refreshQueue: () => queue.refreshAfterRelocation(true),
    renderQueue: queue.renderQueue, replaceInGroup: demoGroups.replacePart,
    addPieces: addSplitPieces, // Add its maps on a damaged row whose repair's maps are split (#1735)
  });
  setRepairDemoHandlers(repairHandlers);
  setDetailDamageWarning(createDetailDamageWarning({ getHandlers: () => repairHandlers, redraw: () => queue.redrawSelected(), tries: startAfterDamage({ getRepair: () => repairHandlers.repair, getGamePath: readHlPath, isBusy: () => batchGuard.isHeld() || isScanning() }) })); // Highlight Details' warning (#1668) and the highlights after the damage (#2299)

  // Configuration's paths, capture mode, OBS and HLAE FFmpeg: config_wiring.js.
  initConfigWiring({ persistAppSettings });
  // Configuration > Players (#428): players_ui.js.
  createPlayersUi({
    getDemos: queue.getDemos,
    getHlPath: readHlPath,
    getGameFolder,
    persist: () => persistAppSettings(),
  }).refresh();

  // ── Demo list footer helper ────────────────────────────────────────────────
  function updateDemoFooter(demos) {
    renderQueueFooter(demos);
    setup?.refresh();
    // The HLTV pick's lists follow the queue: filled while it was empty they
    // are disabled, and a disabled list never opens to refill itself.
    hltvPick.refresh();
  }

  // Which match and half each queued demo is (#685): queue_match_groups.js.
  // Runs after a scan and a project load. The Group by dropdown (#823):
  // queue_group_by.js; grouped by match, a regroup also reads uncached demos.
  const { regroup: regroupMatches, followRelocated } = createQueueMatchGroups({
    getDemos: queue.getDemos,
    renderQueue: () => queue.renderQueue(),
    parseMissingByDefault: isGroupedByMatch,
    onGrouped: demoGroups.offer,
  });
  createQueueGroupBy({
    getDemos: queue.getDemos,
    renderQueue: () => queue.renderQueue(),
    regroupMatches: (opts) => regroupMatches(opts),
  });
  createQueueSortBy({ renderQueue: () => { queue.renderQueue(); queue.redrawSelected(); } });

  // Add Demo Files / Add Folder, Cancel Scan and the scan itself:
  // queue_scan.js. Declared before anything can start a scan; the earlier
  // callers above reach triggerAutoScan and scanFor through closures.
  const { triggerAutoScan, scanFor, addDemoFolder, addDroppedPaths, isScanning } = createQueueScan({
    getDemos: queue.getDemos,
    setSelectedDemoIdx: queue.setSelectedIdx,
    getSelectedDemoIdx: queue.getSelectedIdx,
    selectDemoAndRenderDetail: queue.select,
    updateDemoFooter: (demos) => updateDemoFooter(demos),
    markProjectDirty: () => markProjectDirty(),
    readScanWorkers: () => readScanWorkers(),
    offerIdenticalCopies: (copies, pickedFiles) => offerIdenticalCopies(copies, pickedFiles),
    rememberRecentFolder: (folder) => demoFolders.recordVisit(folder),
    persistAppSettings: () => persistAppSettings(),
    regroupMatches: (opts) => regroupMatches(opts),
    getTakeIndex: () => takeIndex,
    settleCopies: coveredDemos.settleAdded, noteSaved: projectSession.noteSaved, noteOwnChange: projectSession.noteOwnChange,
  });

  // Demos and folders dropped from Windows (#530): demo_drop.js.
  createDemoDrop({ addDroppedPaths, isScanning });

  // Demos an older DoD Studio scanned, offered for a rescan when a project
  // opens: project_rescan.js.
  const { offerRescan } = createProjectRescan({
    getDemos: queue.getDemos,
    scan: (paths) => triggerAutoScan(paths),
  });
  // After an update, every recent session's outdated demos at once (#938).
  const rescanRecent = createRescanRecent({
    getRecent: () => recentProjects.list(),
    session: projectSession,
    getDemos: queue.getDemos,
    scan: (paths, opts) => triggerAutoScan(paths, opts),
    isScanning: () => isScanning(),
    isSetupOpen: () => !!setup?.isOpen(),
    persistAppSettings: () => persistAppSettings(),
  });

  // Top nav, Configuration tabs and Capture Studio subtabs: nav_tabs.js.
  startNavTabs();

  // Initialize Capture Batch UI
  // Shared by both auto-status paths (a verified capture, a finished render):
  // both tables read status and neither observes the streak objects on its
  // own, so re-render both — the Master Queue for its Pending/Captured/
  // Rendered counts, and the detail view for the per-row status dropdowns.
  const onHighlightStatusChange = () => {
    markProjectDirty();
    queue.renderQueue();
    queue.redrawSelected();
  };

  const reviewMode = initReviewMode({
    getDemos: queue.getDemos,
    getCheckedPaths: getCheckedDemoPaths,
    getShownPaths, inQueueOrder,
    getRecorders: getQueueRecorders,
    recorderOf: queueRecorderOf,
    onChanged: onHighlightStatusChange,
    getGamePath: readHlPath,
    hltvPick,
    // Review reaching a demo whose file is gone asks what to do: review_missing_demos.js.
    settleMissingDemos: localCopies.thenOffer(createReviewMissingDemos({ getDemos: queue.getDemos, lookMissing, locateDemoByHand, useFoundCopies,
      confirmTrackedRemove: (demo) => requestTrackedDeleteConfirm(demo), removeDemo: removeQueuedDemo })),
    sameHighlights,
  });
  startNewUi({ session: projectSession, getDemos: queue.getDemos, getTakeIndex: () => takeIndex, reviewMode, copies: coveredDemos, addDemos: (paths) => triggerAutoScan(paths, { leaveOutCopies: true, staysOpen: true }), clips: { queue, sameHighlights, getProjectTeams: () => projectTeams, markDirty: () => markProjectDirty() }, persist: () => persistAppSettings() }); // the new look's switch
  // Right-click menu on the queue's rows: demo_context_menu.js.
  startDemoContextMenu({ startReview: reviewMode.startReview, ensureDemoFiles, demoGroupActions: demoGroups.menuActions });
  // The in-game Review tab's From the start / From here (#1142).
  startReviewFromGame({ getDemos: queue.getDemos, startReview: reviewMode.startReview, isScanning,
    scan: (paths) => triggerAutoScan(paths, { pickedFiles: true }) });
  startDamagedDemoToasts({ getDemos: queue.getDemos, repairQueuedDemo, isHeld: batchGuard.isHeld }); // the game's damaged-demo notice (#1373)
  startUnreadSettingsNotice(); // settings this version couldn't read show their default (#1623)
  startHintsNotice(); // once after ds_hud_hide_hints became ds_hud_hide_mg_hint (#1819)
  createSettingValues({ getRequest: configCheckRequest }); // Capture > Commands' Show Setting Values (#478)

  initCaptureUI(() => ({
    scanPaths: demoFolders.pinned(),
    targetDrives: folderPools.targetDrives(),
    currentScannedDemos: queue.getDemos(),
    projectPath: projectSession.currentPath(),
  }), persistAppSettings, onHighlightStatusChange, () => takeIndex, folderPools.updateExportPoolIndicator, localCopies.batchReady(captureDemosReady));
  createObsCaptureTest({ getState: () => ({ targetDrives: folderPools.targetDrives() }), persist: () => persistAppSettings() });
  createWatchInGame({ getState: () => ({ targetDrives: folderPools.targetDrives() }), offerLocalCopies: localCopies.offerFor });
  // Saving, renaming or deleting a profile changes its name in the capture
  // summary strip without touching a field the strip listens to.
  initCommandProfiles({
    getLists: getCommandsState,
    applyLists: applyCommandsState,
    onChange: () => { persistAppSettings(); renderCaptureSummary(); },
  });

  // Initialize Render Studio UI. First arg doubles as Render's scan-input
  // locations (folder_pools.js).
  initRenderPresets({ onChange: persistAppSettings });
  initCombineClips({
    finishedRenders: () => finishedRenderOutputs(),
    ffmpegPath: () => document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || null,
  });
  initRenderUI(folderPools.targetDrivesInEffect, folderPools.renderExportDirsInEffect, persistAppSettings, {
    getTakeIndex: () => takeIndex,
    getAllDemos: queue.getDemos,
    getProjectTeams: () => projectTeams,
    markDirty: () => markProjectDirty(),
    onStatusChange: onHighlightStatusChange
  });

  // "When a batch finishes" (#440): queues a verified batch's takes into the
  // Render tab's own queue. capture_pane.js hands it each verified batch.
  initFinishClips({
    getExportDirs: folderPools.renderExportDirsInEffect,
    getClipNames: (exportDirs) => clipNamesForTakes(
      takeIndex, queue.getDemos(), getClipNameTemplate(),
      { maxLength: maxNameLength(exportDirs), projectTeams },
    ),
    onSettingsChange: persistAppSettings,
  });
  // "After a clip is finished" (#644): the setting, and the backend's reports. It and the
  // next one decide whether a batch bigger than the drive may start.
  initTakeCleanup({ onSettingsChange: () => { persistAppSettings(); refreshLaunchGuard(); } });
  startLastBatchDeletes(); // Last Batch hears the takes Studio deletes (#2272)
  // "Render while capturing" (#861): queues each take as the batch records it.
  initRenderWhileCapturing({ onSettingsChange: () => { persistAppSettings(); refreshLaunchGuard(); } });

  // Render-batch crash-recovery prompt — checked once on startup, same
  // pattern as dev's StartupState::PendingRenderRecovery. Render is now a
  // subtab of the single 'workspace' nav destination, not its own navKey.
  checkRenderRecoveryOnStartup(() => {
    switchNavTab('workspace');
    setCaptureDetailSubtab('render');
  });

  checkObsOrphanOnStartup();

  // A batch that ran while Studio was closed (#545): mark its finished clips,
  // and offer to capture the ones it never got to (#20).
  createBatchCatchUp({ getDemos: queue.getDemos, getTakeIndex: () => takeIndex,
    getSessionPath: projectSession.currentPath, onStatusChange: onHighlightStatusChange,
    openProject, startCapture: startCaptureFromOffer, saveIfOnlyChange: projectSession.saveIfOnlyChange }).start();

  // Window close and page reload with a batch running or unsaved work: close_guard.js.
  startCloseGuard({ needsSavePrompt, requestUnsavedChangesConfirmation,
    flushReviewLibrary: reviewLibrary.flush, persistAppSettings });

  // Clear Untracked / Selected / All and the tracked-work modal:
  // queue_actions.js.
  const { requestTrackedDeleteConfirm } = createQueueActions({
    getDemos: queue.getDemos,
    replaceDemos: (demos) => queue.replace(demos),
    saveProjectSession: () => saveProjectSession(),
    saveTargetLine: () => projectSession.saveTargetLine(),
  });

  initMasterPane(queue.remove, requestTrackedDeleteConfirm, locateDemoByHand, (demo) => useFoundCopies([demo]), (demo, update) => splitQueuedDemo(demo, { update }));
  // capture_pane.js owns the Scheduled Command list, so the floor check reads
  // it from there rather than keeping a second copy.
  initRollFloors(() => getCommandsState().custom_commands);
  // Map warnings, demo links and the checks that follow the hl.exe path: hl_path_watch.js.
  startHlPathWatch({ renderQueue: () => { queue.renderQueue(); queue.redrawSelected(); } });
  // #441: the preview uses the selected demo's first checked highlight (its
  // first highlight when none is checked); a settled template change is
  // saved and redraws the automatic names in Highlight Details.
  initClipNameSettings({
    getHighlight: () => {
      const demo = queue.selectedDemo();
      const own = demo ? listedStreaks(demo) : [];
      const streak = own.find((s) => s.selected) || own[0];
      return streak ? { demo, streak } : null;
    },
    getExportDirList: folderPools.renderExportDirsInEffect,
    getProjectTeams: () => projectTeams,
    onChange: () => {
      persistAppSettings();
      queue.redrawSelected();
    },
  });

  initDetailPane(queue.getDemos, () => {
    // Fired on every detail-pane re-render, not just edits (also runs when
    // switching the selected demo, or after a capture/render completes) —
    // selection moves required capture bytes (refreshLaunchGuard) and status
    // moves the Master Queue's Highlights/Pending/Captured/Rendered columns
    // (renderMasterList), both cheap enough to just always re-derive here.
    // Must NOT mark the project dirty — see onDirty below for that.
    refreshLaunchGuard({ targetDrives: folderPools.targetDrives(), currentScannedDemos: queue.getDemos() });
    queue.renderQueue();
    refreshClipNamePreview();
  }, () => {
    // Fired only from an actual highlights-table field edit (selection,
    // kill range, status, notes) — all of it is part of the `demos` written
    // by saveProjectSession(), so all of it marks the project dirty.
    markProjectDirty();
  }, { getProjectTeams: () => projectTeams, getTakeIndex: () => takeIndex, ensureDemoFiles, offerLocalCopies: localCopies.offer, refusePreview: reviewMode.refusePreview, sameHighlights });

  // The Demo Analyzer's Explorer shares the pinned folders with Capture Studio.
  demoFolders.startAnalyzerPane();
  layoutSplits.start();

  setup = createSetup({
    getDemos: queue.getDemos,
    getScanPaths: demoFolders.all,
    getTargetDrives: folderPools.targetDrives,
    getRenderExportDirs: folderPools.renderExportDirs,
    captureFolders: folderPools.captureFolders,
    renderFolders: folderPools.renderFolders,
    addDemoFolder: (folder) => addDemoFolder(folder),
    persistAppSettings: () => persistAppSettings(),
    dismissed: savedSetupDismissed,
  });
  // The one-time look at the pins older builds' + Add Folder made (#533).
  setup.start().finally(() => offerPinnedReview({
    getPinned: demoFolders.pinned,
    unpin: demoFolders.unpin,
    isSetupOpen: () => setup.isOpen(),
    persist: () => persistAppSettings(),
  }))
    // One startup prompt at a time: the rescan offer (#938) waits for the pins review.
    .finally(() => rescanRecent.offerAfterUpdate().catch((err) => console.error("Rescan recent sessions:", err)));

  startOpenFromExplorer({ openProject, isScanning, persist: () => persistAppSettings(),
    addDemosToQueue: (paths) => triggerAutoScan(paths, { pickedFiles: true, leaveOutCopies: true }) });
  startFindByPlayer({ getDemos: queue.getDemos, getPinnedFolders: demoFolders.pinned, addDemos: (paths) => triggerAutoScan(paths, { pickedFiles: true, leaveOutCopies: true }) });

  // Ctrl+N/O/S, swallowed reload keys, no browser context menu: app_shortcuts.js.
  startAppShortcuts();
  // The boot ran: public/boot_watchdog.js stops waiting for it.
  window.dodStudioBoot?.done();
});