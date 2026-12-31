// settings_sync.js
// The app settings file and the Configuration form: what persistAppSettings
// saves (read from the form and main.js's lists), and the form half of the
// startup load. Moved out of main.js (#683), which keeps the lists themselves
// (pinned folders, capture drives, ...) and hands them over through getState().

import { saveSettings, logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { getCommandsState, getFastForwardStep, setFastForwardStep } from './capture_pane.js';
import { renderTimingDiagram } from './timing_diagram.js';
import { readReviewSettings, applyReviewSettings } from './review_settings.js';
import { readKillGaps, applyKillGaps } from './kill_gaps_setting.js';
import { scanRateSettings, applyScanRateSettings } from './rescan_estimate.js';
import { rescanOfferSettings, applyRescanOfferSettings } from './rescan_recent.js';
import { getDemoRenameTemplates, setDemoRenameTemplates } from './demo_rename_ui.js';
import { updateNotificationSettings } from './os_notifications.js';
import { numberField } from './number_field.js';
import { setClipNameTemplate, getFormClipNameTemplate } from './clip_name_ui.js';
import { getCommandProfiles, getActiveCommandProfile, getBuiltinProfileNotice } from './command_profiles_ui.js';
import { setRenderPresets, getRenderPresets } from './render_presets_ui.js';
import { getTakeCleanupSetting, setTakeCleanupSetting } from './take_cleanup.js';
import { getRenderWhileCapturing, setRenderWhileCapturing } from './render_while_capturing.js';
import { readWindowsDriveKeepFree, applyWindowsDriveKeepFree } from './windows_drive_setting.js';
import { readResumableRenders, applyResumableRenders } from './resumable_renders_setting.js';
import { readRenderColours, applyRenderColours } from './render_colours_setting.js';
import { getGameFolder, setGameFolder } from './game_folder_ui.js';
import { getPlayers, setPlayers } from './players_ui.js';
import { refreshHookDllRow } from './hook_dll_row.js';
import { readNewUi, applyNewUi } from './new_ui_switch.js';
import { setupUseSettings, applySetupUseSettings } from './setup_use.js';
import { getHiddenInstalls, setHiddenInstalls } from './install_picker.js';
import { getPickFolders, setPickFolders } from './pick_path.js';
import { getLocalCopyFolder, setLocalCopyFolder } from './local_copies.js';
import { savedDemOpenTarget, applyDemOpenTarget } from './file_types_settings.js';
import { getKeptJsonProjects, setKeptJsonProjects } from './project_convert.js';
import { getPinnedReviewed, setPinnedReviewed } from './pinned_review.js';
import { loadPcId, getPcId, setFormReader, noteFormSaved } from './project_settings.js';
import { setSelectKeeping, selectValueKeeping } from './select_keep.js';

// "Max Concurrent Renders" as last loaded or saved. Its box saves on every
// keystroke and a running batch follows the save, so a box emptied to type
// another number keeps this one: a default could start or stop a render.
let rendersAtOnce = 2;

/**
 * @param {object} app  What this needs from main.js: getState() the lists the
 *   form doesn't hold ({ scanPaths, demoFolderHistory, recentProjects, scanFoldersForDemos,
 *   analyzerExplorerWidth, targetDrives, renderExportDirs, scanWorkers,
 *   setupDismissed }),
 *   and currentCaptureMode().
 */
export function createSettingsSync({ getState, currentCaptureMode }) {
  // Set when the startup load failed, reading the file or filling the form from
  // it (#2445): some or all of the form then holds its blank defaults (Flush
  // Decals off over a saved on, empty paths), so no save may write them over
  // the file (#1820 review).
  let loadFailed = false;
  function settingsLoadFailed() {
    loadFailed = true;
  }

  /** The startup load threw. After a failed read there is nothing to add:
   *  getSettings has shown its toast. Otherwise the file was read and the
   *  error came while the form was being filled, so what comes after it is
   *  still blank: saves stop the same way, and the user is told (#2445). */
  function settingsFillFailed(err) {
    console.error('Error loading startup settings:', err);
    if (loadFailed) return;
    settingsLoadFailed();
    const message = err?.message ?? String(err);
    logFrontendEvent(STRINGS.IPC.settingsFillFailedLog(message, err?.stack ?? STRINGS.ERROR_REPORTER.NO_STACK));
    // Sticky: it says that this session's changes are not saved.
    showToast(STRINGS.IPC.SETTINGS_FILL_FAILED, 'error', 0, { sticky: true });
  }

  // The settings file's values as the form holds them now: what
  // persistAppSettings saves, and what an open project's own settings are
  // copied from and compared with (project_settings.js, #1085).
  function settingsPayloadFromForm() {
    const state = getState();
    const hlaePath = document.querySelector('#hlae-path-input')?.value?.trim() || "";
    const hlPath = document.querySelector('#hl-path-input')?.value?.trim() || "";
    const ffmpegPath = document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || null;
    const goldsrcHooksDllPath = document.querySelector('#goldsrc-hooks-dll-path-input')?.value?.trim() || null;
    const captureFps = numberField('#config-capture-fps', 120, { integer: true, positive: true });
    const obsCaptureFps = numberField('#config-obs-capture-fps', 120, { integer: true, positive: true });
    // 0 = empty: Start is blocked in AGR mode; elsewhere DEFAULT_AGR_FPS is only a fallback (PatcherConfig::effective_agr_fps).
    const agrFps = numberField('#config-agr-fps', 0, { integer: true, positive: true });
    const preRoll = numberField('#config-pre-roll', 5.0);
    const postRoll = numberField('#config-post-roll', 1.0);

    const resWidth = numberField('#config-res-width', 1280, { integer: true, positive: true });
    const resHeight = numberField('#config-res-height', 720, { integer: true, positive: true });
    // Off when the element is missing, as a fresh install's backend default
    // is (#1820).
    const decalFlush = document.querySelector('#config-decal-flush')?.checked ?? false;
    const captureMode = currentCaptureMode();
    // Derived from the mode, never read from the checkbox — the select is the
    // authority and the checkbox is a compatibility mirror.
    const ffmpegCapture = captureMode === 'direct_to_video';
    const ffmpegCaptureCodec = selectValueKeeping(document.querySelector('#config-capture-codec'), 'utvideo');
    const obsHost = document.querySelector('#config-obs-host')?.value?.trim() || '127.0.0.1';
    const obsPort = parseInt(document.querySelector('#config-obs-port')?.value, 10) || 4455;
    const obsPassword = document.querySelector('#config-obs-password')?.value || '';
    const obsExePath = document.querySelector('#config-obs-exe-path')?.value?.trim() || '';

    const autoClearLogs = document.querySelector('#config-auto-clear-logs')?.checked || false;
    const autoClearTempDemos = document.querySelector('#config-auto-clear-temp-demos')?.checked ?? true;

    // OS notification toggles (issue #98), with the backend's defaults when
    // an element is missing: the three per-demo / per-clip ones off, the rest
    // on. `?? true` rather than `|| false` for those, which would silently
    // disable them.
    const notifyPatching = document.querySelector('#config-notify-patching')?.checked ?? false;
    const notifyDemoLoading = document.querySelector('#config-notify-demo-loading')?.checked ?? false;
    const notifyBetweenClips = document.querySelector('#config-notify-between-clips')?.checked ?? false;
    const notifyCapturesDone = document.querySelector('#config-notify-captures-done')?.checked ?? true;
    const notifyRendersDone = document.querySelector('#config-notify-renders-done')?.checked ?? true;
    const notifyError = document.querySelector('#config-notify-error')?.checked ?? true;
    const notifyUpdates = document.querySelector('#config-notify-updates')?.checked ?? true;
    const updateChannel = selectValueKeeping(document.querySelector('#config-update-channel'), 'stable');
    const autoCheckUpdates = document.querySelector('#config-auto-check-updates')?.checked ?? true;
    const autoCheckHlae = document.querySelector('#config-auto-check-hlae')?.checked ?? null;

    const recordStartLead = numberField('#config-record-start-lead', 5.0);
    const recordStopTrail = numberField('#config-record-stop-trail', 5.0);
    const initialDelay = numberField('#config-initial-delay', 3.0);
    // No longer on the form (the Timing tab's FF Speed box is gone); the
    // saved value goes back as it came.
    const fastForwardSpeed = getFastForwardStep();

    const saveLocalPatchedCopy = document.querySelector('#config-save-local-patched')?.checked || false;
    const hookRunsBatch = document.querySelector('#config-hook-runs-batch')?.checked ?? true;
    const keepGameBehind = document.querySelector('#config-keep-game-behind')?.checked ?? true;

    const renderCodec = selectValueKeeping(document.querySelector('#render-codec-select'), 'prores_422');
    const renderCustomCodecArgs = document.querySelector('#render-custom-codec-input')?.value || '';
    const renderFps = parseInt(document.querySelector('#render-fps-input')?.value, 10) || 300;
    rendersAtOnce = numberField('#render-max-concurrent-input', rendersAtOnce, { integer: true, positive: true });
    const scanWorkers = state.scanWorkers;
    // "When a batch finishes" (#440). Off unless the select says otherwise.
    const finishClipsAfterBatch = document.querySelector('#config-finish-clips')?.value === 'finish';
    const finishCodecObs = selectValueKeeping(document.querySelector('#config-finish-codec-obs'), 'source_copy');
    const finishCodecVideo = selectValueKeeping(document.querySelector('#config-finish-codec-video'), 'render_tab');
    const finishCodecFrames = selectValueKeeping(document.querySelector('#config-finish-codec-frames'), 'render_tab');

    const { init_commands, custom_commands } = getCommandsState();

    const settingsPayload = {
      hlae_path: hlaePath,
      hl_path: hlPath,
      game_folder: getGameFolder(),
      ffmpeg_path: ffmpegPath,
      goldsrc_hooks_dll_path: goldsrcHooksDllPath,
      pinned_folders: state.scanPaths,
      demo_folder_history: state.demoFolderHistory,
      recent_projects: state.recentProjects || [],
      dem_open_target: savedDemOpenTarget(),
      kept_json_projects: getKeptJsonProjects(),
      scan_folders_for_demos: state.scanFoldersForDemos,
      analyzer_explorer_width: state.analyzerExplorerWidth,
      capture_split_left_permille: state.captureSplitLeftPermille ?? null,
      analyzer_demos_height_px: state.analyzerDemosHeightPx ?? null,
      // Overviews panel widths and the Render / Auditor table heights (layout_splits.js).
      ...(state.layoutPxSplits ?? {}),
      language: "en",
      capture_fps: captureFps,
      obs_capture_fps: obsCaptureFps,
      obs_recording_quality: selectValueKeeping(document.querySelector('#config-obs-recording-quality'), ''),
      agr_fps: agrFps,
      pre_roll_seconds: preRoll,
      post_roll_seconds: postRoll,
      resolution_width: resWidth,
      resolution_height: resHeight,
      decal_flush: decalFlush,
      ffmpeg_capture: ffmpegCapture,
      ffmpeg_capture_codec: ffmpegCaptureCodec,
      capture_mode: captureMode,
      obs_host: obsHost,
      obs_port: obsPort,
      obs_password: obsPassword,
      obs_exe_path: obsExePath,
      auto_clear_logs: autoClearLogs,
      auto_clear_temp_demos: autoClearTempDemos,
      notify_patching: notifyPatching,
      notify_demo_loading: notifyDemoLoading,
      notify_between_clips: notifyBetweenClips,
      notify_captures_done: notifyCapturesDone,
      notify_renders_done: notifyRendersDone,
      notify_error: notifyError,
      notify_updates: notifyUpdates,
      update_channel: updateChannel,
      auto_check_updates: autoCheckUpdates,
      auto_check_hlae: autoCheckHlae,
      clip_name_template: getFormClipNameTemplate(),
      demo_rename_pov_template: getDemoRenameTemplates().pov,
      demo_rename_hltv_template: getDemoRenameTemplates().hltv,
      demo_rename_lowercase: getDemoRenameTemplates().lowercase,
      audit_look_in_zips: !!document.querySelector('#audit-look-in-zips')?.checked,
      // On unless unticked, matching the backend default (#531).
      scan_include_subfolders: document.querySelector('#scan-include-subfolders')?.checked ?? true,
      record_start_lead: recordStartLead,
      record_stop_trail: recordStopTrail,
      initial_delay: initialDelay,
      fast_forward_speed: fastForwardSpeed,
      kill_gaps: readKillGaps(),
      target_drives: state.targetDrives,
      init_commands,
      custom_commands,
      command_profiles: getCommandProfiles(),
      command_profile_active: getActiveCommandProfile(),
      builtin_profile_notice: getBuiltinProfileNotice(),
      save_local_patched_copy: saveLocalPatchedCopy,
      hook_runs_batch: hookRunsBatch,
      keep_game_behind: keepGameBehind,
      render_codec: renderCodec,
      render_custom_codec_args: renderCustomCodecArgs,
      render_fps: renderFps,
      render_max_concurrent: rendersAtOnce,
      render_presets: getRenderPresets(),
      scan_workers: scanWorkers,
      render_export_dirs: state.renderExportDirs,
      finish_clips_after_batch: finishClipsAfterBatch,
      finish_codec_obs: finishCodecObs,
      finish_codec_video: finishCodecVideo,
      finish_codec_frames: finishCodecFrames,
      setup_dismissed: !!state.setupDismissed,
      pc_id: getPcId(),
      ...setupUseSettings(),
      pinned_folders_reviewed: getPinnedReviewed(),
      players: getPlayers(),
      hidden_installs: getHiddenInstalls(),
      pick_folders: getPickFolders(),
      local_copy_folder: getLocalCopyFolder(),
      ...readReviewSettings(),
      ...scanRateSettings(),
      // "After a clip is finished" (#644).
      ...getTakeCleanupSetting(),
      // "Render while capturing" (#861).
      ...getRenderWhileCapturing(),
      // "Keep free on the Windows drive" (#1430).
      windows_drive_keep_free_gb: readWindowsDriveKeepFree(),
      render_resumable: readResumableRenders(),
      render_colours: readRenderColours(),
      new_ui: readNewUi(),
      ...rescanOfferSettings(),
    };
    return settingsPayload;
  }
  // Nothing to read after a failed load: the form's blank defaults must not
  // become a project's own settings either.
  setFormReader(() => (loadFailed ? null : settingsPayloadFromForm()));

  /** Saves the settings file. A failed save is toasted by saveSettings and
   *  never rejects here, since most callers don't wait for it; the answer
   *  says whether it failed, for the close guard, which keeps Studio open
   *  then (#2012). A save skipped after a failed startup load is no failure:
   *  skipping it is what keeps the file. */
  async function persistAppSettings() {
    if (loadFailed) {
      logFrontendEvent(STRINGS.IPC.SETTINGS_SAVE_SKIPPED);
      return { failed: false };
    }
    const settingsPayload = settingsPayloadFromForm();
    // Until the Project settings page exists, an edit here changes the open
    // project's own settings too.
    noteFormSaved(settingsPayload);
    // Reflects a just-flipped toggle immediately, rather than waiting on the
    // save round-trip below to come back through a settings reload.
    updateNotificationSettings(settingsPayload);
    try {
      await saveSettings(settingsPayload);
    } catch (err) {
      console.error("Error auto-saving settings:", err);
      return { failed: true, error: err };
    }
    return { failed: false };
  }

  return { persistAppSettings, settingsLoadFailed, settingsFillFailed };
}

/**
 * Fills the Configuration form from a loaded settings file. main.js applies
 * the lists and command state afterwards. Returns true when the file needs
 * saving back once: it had no PC id (#1085), and one was made.
 * @param {object} settings  get_settings' answer
 * @param {object} app  refreshHlaeFfmpegStatus() and applyCaptureModeUI()
 *   from main.js
 */
export function applySettingsToForm(settings, { refreshHlaeFfmpegStatus, applyCaptureModeUI }) {
  const pcIdMade = loadPcId(settings.pc_id);
  if (settings.hlae_path) {
    const inputEl = document.querySelector('#hlae-path-input');
    if (inputEl) inputEl.value = settings.hlae_path;
  }
  if (settings.hl_path) {
    const inputEl = document.querySelector('#hl-path-input');
    if (inputEl) inputEl.value = settings.hl_path;
    // The game folder is only known once the persisted path lands here, so
    // this is where the config scan can first say anything useful.
    // Deferred: the init commands hydrate later in this same load, and the
    // warning is about how those two interact.
  }
  // Always, so a file without one (written before #402) shows `dod`.
  setGameFolder(settings.game_folder);
  // Always, so a file without a table (written before #428) shows the defaults.
  setPlayers(settings.players);
  setHiddenInstalls(settings.hidden_installs);
  // Each Browse button's last folder (#936).
  setPickFolders(settings.pick_folders);
  setLocalCopyFolder(settings.local_copy_folder);
  if (settings.ffmpeg_path) {
    const inputEl = document.querySelector('#ffmpeg-override-path-input');
    if (inputEl) inputEl.value = settings.ffmpeg_path;
  }
  if (settings.goldsrc_hooks_dll_path) {
    const inputEl = document.querySelector('#goldsrc-hooks-dll-path-input');
    if (inputEl) inputEl.value = settings.goldsrc_hooks_dll_path;
  }
  // Always: a release build hides the row unless a path is set.
  refreshHookDllRow();
  if (settings.hlae_path) {
    // Issue #101: this reads both #hlae-path-input and
    // #ffmpeg-override-path-input, so it has to run after *both* are
    // populated above, not right after hlae_path alone — calling it
    // there read the override field before its own value had landed,
    // silently fell back to the bare "ffmpeg" PATH lookup, and produced
    // a false "there is no file at \"ffmpeg\"" warning that then never
    // got re-checked, since setting .value programmatically fires no
    // 'change' event to trigger main.js's listener.
    //
    // Not awaited: it is a status line, and blocking startup on a
    // filesystem check of somebody else's install directory would trade a
    // real cost for a cosmetic one.
    refreshHlaeFfmpegStatus();
  }
  if (settings.capture_fps) {
    const inputEl = document.querySelector('#config-capture-fps');
    if (inputEl) inputEl.value = settings.capture_fps;
  }
  if (settings.obs_capture_fps) {
    const inputEl = document.querySelector('#config-obs-capture-fps');
    if (inputEl) inputEl.value = settings.obs_capture_fps;
  }
  // The selects a newer Studio may add values to keep a value they don't
  // offer for the save (#1580, select_keep.js): these, the finish codecs,
  // ".dem files open in" and the Review controls. Not the capture mode,
  // which must show a mode this build can run.
  setSelectKeeping(
    document.querySelector('#config-obs-recording-quality'), settings.obs_recording_quality, 'standard',
  );
  // 0 stays an empty box, whose placeholder is only a hint (config_wiring.js).
  if (settings.agr_fps > 0) {
    const inputEl = document.querySelector('#config-agr-fps');
    if (inputEl) inputEl.value = settings.agr_fps;
  }
  // `!= null`, not truthiness: 0 is a real value for the five timing
  // fields, and a truthy check skipped restoring it.
  if (settings.pre_roll_seconds != null) {
    const inputEl = document.querySelector('#config-pre-roll');
    if (inputEl) inputEl.value = settings.pre_roll_seconds;
  }
  if (settings.post_roll_seconds != null) {
    const inputEl = document.querySelector('#config-post-roll');
    if (inputEl) inputEl.value = settings.post_roll_seconds;
  }
  if (settings.resolution_width) {
    const inputEl = document.querySelector('#config-res-width');
    if (inputEl) inputEl.value = settings.resolution_width;
  }
  if (settings.resolution_height) {
    const inputEl = document.querySelector('#config-res-height');
    if (inputEl) inputEl.value = settings.resolution_height;
  }
  const decalFlushEl = document.querySelector('#config-decal-flush');
  // The backend always sends the field (a file from before it existed loads
  // it on, `decal_flush_when_missing`), so only a true ticks the box.
  if (decalFlushEl) decalFlushEl.checked = settings.decal_flush === true;
  const ffmpegCaptureEl = document.querySelector('#config-ffmpeg-capture');
  if (ffmpegCaptureEl) ffmpegCaptureEl.checked = !!settings.ffmpeg_capture;
  setSelectKeeping(document.querySelector('#config-capture-codec'), settings.ffmpeg_capture_codec, 'utvideo');
  const captureModeEl = document.querySelector('#config-capture-mode');
  if (captureModeEl) {
    // A settings file written before the selector existed has no
    // capture_mode and only ffmpeg_capture, so fall back to it rather than
    // silently resetting the user's choice to frame sequence.
    captureModeEl.value =
      settings.capture_mode || (settings.ffmpeg_capture ? 'direct_to_video' : 'frame_sequence');
  }
  const obsHostEl = document.querySelector('#config-obs-host');
  if (obsHostEl) obsHostEl.value = settings.obs_host || '127.0.0.1';
  const obsPortEl = document.querySelector('#config-obs-port');
  if (obsPortEl) obsPortEl.value = settings.obs_port || 4455;
  const obsPasswordEl = document.querySelector('#config-obs-password');
  if (obsPasswordEl) obsPasswordEl.value = settings.obs_password || '';
  const obsExePathEl = document.querySelector('#config-obs-exe-path');
  if (obsExePathEl) obsExePathEl.value = settings.obs_exe_path || '';
  applyCaptureModeUI();
  // Deliberately NOT checked here at startup — OBS is the user's own
  // program and, like HLAE, is not expected to already be running just
  // because dod-studio opened. The connectivity check runs when actively
  // switching into OBS mode below, and again as Start Capture Batch's
  // own pre-flight (capture_pane.js) — both are moments the user is
  // actually about to use it, unlike app launch.
  const autoClearLogsEl = document.querySelector('#config-auto-clear-logs');
  if (autoClearLogsEl) autoClearLogsEl.checked = !!settings.auto_clear_logs;
  const autoClearTempDemosEl = document.querySelector('#config-auto-clear-temp-demos');
  if (autoClearTempDemosEl) autoClearTempDemosEl.checked = settings.auto_clear_temp_demos !== false;
  // Missing reads as the backend default, the same as the save above: off
  // for the three per-demo / per-clip toasts, on for the rest.
  const notifyPatchingEl = document.querySelector('#config-notify-patching');
  if (notifyPatchingEl) notifyPatchingEl.checked = settings.notify_patching === true;
  const notifyDemoLoadingEl = document.querySelector('#config-notify-demo-loading');
  if (notifyDemoLoadingEl) notifyDemoLoadingEl.checked = settings.notify_demo_loading === true;
  const notifyBetweenClipsEl = document.querySelector('#config-notify-between-clips');
  if (notifyBetweenClipsEl) notifyBetweenClipsEl.checked = settings.notify_between_clips === true;
  const notifyCapturesDoneEl = document.querySelector('#config-notify-captures-done');
  if (notifyCapturesDoneEl) notifyCapturesDoneEl.checked = settings.notify_captures_done !== false;
  const notifyRendersDoneEl = document.querySelector('#config-notify-renders-done');
  if (notifyRendersDoneEl) notifyRendersDoneEl.checked = settings.notify_renders_done !== false;
  const notifyErrorEl = document.querySelector('#config-notify-error');
  if (notifyErrorEl) notifyErrorEl.checked = settings.notify_error !== false;
  const notifyUpdatesEl = document.querySelector('#config-notify-updates');
  if (notifyUpdatesEl) notifyUpdatesEl.checked = settings.notify_updates !== false;
  setSelectKeeping(document.querySelector('#config-update-channel'), settings.update_channel || 'stable', 'stable');
  const autoCheckUpdatesEl = document.querySelector('#config-auto-check-updates');
  if (autoCheckUpdatesEl) autoCheckUpdatesEl.checked = settings.auto_check_updates !== false;
  // A settings file from before this box follows the one above, so someone
  // who turned Studio's own checks off isn't given a new one (#1492).
  const autoCheckHlaeEl = document.querySelector('#config-auto-check-hlae');
  if (autoCheckHlaeEl) autoCheckHlaeEl.checked = settings.auto_check_hlae ?? settings.auto_check_updates !== false;
  applyDemOpenTarget(settings.dem_open_target);
  setKeptJsonProjects(settings.kept_json_projects);
  setClipNameTemplate(settings.clip_name_template);
  setDemoRenameTemplates(
    settings.demo_rename_pov_template, settings.demo_rename_hltv_template, settings.demo_rename_lowercase,
  );
  const lookInZipsEl = document.querySelector('#audit-look-in-zips');
  if (lookInZipsEl) lookInZipsEl.checked = settings.audit_look_in_zips === true;
  setPinnedReviewed(settings.pinned_folders_reviewed);
  const subfoldersEl = document.querySelector('#scan-include-subfolders');
  if (subfoldersEl) subfoldersEl.checked = settings.scan_include_subfolders !== false;
  if (settings.record_start_lead != null) {
    const inputEl = document.querySelector('#config-record-start-lead');
    if (inputEl) inputEl.value = settings.record_start_lead;
  }
  if (settings.record_stop_trail != null) {
    const inputEl = document.querySelector('#config-record-stop-trail');
    if (inputEl) inputEl.value = settings.record_stop_trail;
  }
  if (settings.initial_delay != null) {
    const inputEl = document.querySelector('#config-initial-delay');
    if (inputEl) inputEl.value = settings.initial_delay;
  }
  // All five timing fields are set by this point — reflect the loaded
  // values in the Timings tab's visual timeline (#150).
  renderTimingDiagram();
  setFastForwardStep(settings.fast_forward_speed);
  applyKillGaps(settings.kill_gaps);
  const saveLocalPatchedEl = document.querySelector('#config-save-local-patched');
  if (saveLocalPatchedEl) saveLocalPatchedEl.checked = !!settings.save_local_patched_copy;
  const hookRunsBatchEl = document.querySelector('#config-hook-runs-batch');
  if (hookRunsBatchEl) hookRunsBatchEl.checked = settings.hook_runs_batch !== false;
  // Again: Initial Delay shows only with Seek Between Clips off.
  renderTimingDiagram();
  const keepGameBehindEl = document.querySelector('#config-keep-game-behind');
  if (keepGameBehindEl) keepGameBehindEl.checked = settings.keep_game_behind !== false;
  setSelectKeeping(document.querySelector('#render-codec-select'), settings.render_codec, 'prores_422');
  if (settings.render_custom_codec_args) {
    const inputEl = document.querySelector('#render-custom-codec-input');
    if (inputEl) inputEl.value = settings.render_custom_codec_args;
  }
  if (settings.render_fps) {
    const inputEl = document.querySelector('#render-fps-input');
    if (inputEl) inputEl.value = settings.render_fps;
  }
  if (settings.render_max_concurrent) {
    rendersAtOnce = settings.render_max_concurrent;
    const inputEl = document.querySelector('#render-max-concurrent-input');
    if (inputEl) inputEl.value = settings.render_max_concurrent;
  }
  setRenderPresets(settings.render_presets);
  applyReviewSettings(settings);
  applyScanRateSettings(settings);
  applyRescanOfferSettings(settings);
  if (settings.scan_workers) {
    const inputEl = document.querySelector('#config-scan-workers');
    if (inputEl) inputEl.value = settings.scan_workers;
  }
  const finishClipsEl = document.querySelector('#config-finish-clips');
  if (finishClipsEl) finishClipsEl.value = settings.finish_clips_after_batch ? 'finish' : 'off';
  [['#config-finish-codec-obs', settings.finish_codec_obs],
   ['#config-finish-codec-video', settings.finish_codec_video],
   ['#config-finish-codec-frames', settings.finish_codec_frames]].forEach(([sel, value]) => {
    // A value it doesn't offer leaves the select as it is: assigning one blanks it.
    setSelectKeeping(document.querySelector(sel), value);
  });
  setTakeCleanupSetting(settings.take_after_finish, settings.take_delete_only_when_space_needed);
  setRenderWhileCapturing(settings.render_while_capturing, settings.renders_while_capturing);
  applyWindowsDriveKeepFree(settings.windows_drive_keep_free_gb);
  applyResumableRenders(settings.render_resumable);
  applyRenderColours(settings.render_colours);
  applyNewUi(settings.new_ui);
  applySetupUseSettings(settings);
  return pcIdMade;
}
