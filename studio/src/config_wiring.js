// config_wiring.js
// Configuration's paths, capture mode, OBS and HLAE's FFmpeg: the path
// warnings under each field, the Browse buttons, the capture-mode switch, the
// OBS buttons and the HLAE FFmpeg link. Moved out of main.js (#683); main.js
// calls initConfigWiring once the settings are in the form.

import { confirm } from '@tauri-apps/plugin-dialog';
import { pickPath } from './pick_path.js';
import { hlaeFfmpegStatus, HLAE_FFMPEG_INPUTS } from './hlae_ffmpeg_status.js';
import {
  checkHlaeFfmpeg, linkHlaeFfmpeg, diagnoseExecutablePaths, launchObs, obsCheckOrphan, obsRecoverOrphan,
} from './ipc_bridge.js';
import { captureModeInEffect } from './capture_in_effect.js';
import { refreshLaunchGuard } from './capture_pane.js';
import { renderCaptureSummary } from './capture_summary_ui.js';
import { lookForFfmpeg } from './finish_needs.js';
import { onSettingsInEffectChange } from './project_settings.js';
import { runObsConnectionTest, startObsSetupWarnings } from './obs_connection_ui.js';
import { isNewUiShown } from './new_ui_switch.js';
import { themedConfirm } from './themed_confirm.js';
import { confirmInTurn } from './themed_confirm_turn.js';
import { showToast } from './toast.js';
// The Steam-install and program-name checks (#373) are shared with the
// Setup window (#599).
import { EXE_NAMES, usesPlayFolder, wrongExeName } from './setup_checklist.js';
import { sameDriveLines } from './same_drive_warning.js';
import { STRINGS } from './strings.js';
import { createGameFolderUi, getGameFolder } from './game_folder_ui.js';
import { wireReviewSettings } from './review_settings.js';
import { refreshHookDllRow } from './hook_dll_row.js';
import { initHookDllPicker, refreshHookDllPicker } from './hook_dll_picker.js';
import { createInstallPicker } from './install_picker.js';
import { createMenuScaleSetting } from './menu_scale_setting.js';
import { startWindowsDriveKeepFree } from './windows_drive_setting.js';
import { startResumableRenders } from './resumable_renders_setting.js';
import { startRenderColours } from './render_colours_setting.js';

// ── Path Routing: does each configured path point at a real file? ────────────
// These fields accepted anything. `validate_paths` only ran at capture launch,
// so a typo sat there looking correct until a batch failed minutes later — and
// the FFmpeg override was never checked at all. The complaint goes under the
// field that caused it rather than into a banner elsewhere, so it is visible
// while you are still looking at the box you typed into.
const PATH_FIELDS = [
  ['#hl-path-input', '#hl-path-warning'],
  ['#hlae-path-input', '#hlae-path-warning'],
  ['#ffmpeg-override-path-input', '#ffmpeg-path-warning'],
  ['#goldsrc-hooks-dll-path-input', '#goldsrc-hooks-path-warning'],
];

/** Under the capture and clip folder lists: a folder on the same drive as
 *  one above it adds no room (the Setup window says the same). Each folder's
 *  drive is the one its files land on, past a junction (#2056), or its own
 *  letter when that can't be asked. `kind` is 'captures' or 'clips'. The
 *  lines, and which of two quick changes draws, are same_drive_warning.js's. */
export async function refreshSameDriveWarning(paths, kind = 'captures') {
  const box = document.querySelector(kind === 'clips' ? '#render-export-dir-same-warning' : '#target-drive-same-warning');
  if (!box) return;
  const lines = await sameDriveLines(paths, kind);
  if (!lines) return;
  box.textContent = lines.join('\n');
  box.style.whiteSpace = 'pre-line';
  box.style.display = lines.length ? '' : 'none';
}

export async function refreshPathWarnings() {
  const rows = PATH_FIELDS
    .map(([input, warning]) => ({
      input: document.querySelector(input),
      warning: document.querySelector(warning),
    }))
    .filter((r) => r.input && r.warning);
  // Start stays disabled while the hl.exe or HLAE path is blank: re-check it
  // whenever a path changes. The capture summary strip's finish part (#443)
  // waits for a look for FFmpeg.
  refreshLaunchGuard();
  lookForFfmpeg().then(renderCaptureSummary);
  if (!rows.length) return;

  let states;
  try {
    states = await diagnoseExecutablePaths(rows.map((r) => r.input.value?.trim() || ""));
  } catch {
    // Already logged by the bridge. Clear rather than leave a stale complaint
    // standing next to a path it may no longer describe.
    rows.forEach((r) => { r.warning.style.display = 'none'; });
    return;
  }

  const expectedExe = { 'hl-path-input': EXE_NAMES.hl, 'hlae-path-input': EXE_NAMES.hlae };
  rows.forEach((row, i) => {
    let message = "";
    const expected = expectedExe[row.input.id];
    const wrong = expected && wrongExeName(row.input.value, expected);
    if (states[i] === 'not_found') message = STRINGS.CAPTURE_CONFIG.PATH_NOT_FOUND;
    else if (states[i] === 'not_a_file') message = STRINGS.CAPTURE_CONFIG.PATH_IS_A_FOLDER;
    else if (wrong) message = STRINGS.CAPTURE_CONFIG.wrongExe(wrong, expected);
    else if (row.input.id === 'hl-path-input' && usesPlayFolder(row.input.value, getGameFolder())) {
      message = STRINGS.CAPTURE_CONFIG.HL_PATH_PLAY_INSTALL;
    }
    // 'empty' says nothing on purpose: these are legitimately blank before they
    // are filled in, and the FFmpeg override is optional entirely.
    row.warning.textContent = message;
    row.warning.style.display = message ? '' : 'none';
  });
}

/** The selected capture mode id, defaulting to the path that always works. */
/**
 * OBS connection fields as the settings form currently holds them.
 */
function obsSettingsFromForm() {
  return {
    host: document.querySelector('#config-obs-host')?.value?.trim() || '127.0.0.1',
    port: parseInt(document.querySelector('#config-obs-port')?.value, 10) || 4455,
    password: document.querySelector('#config-obs-password')?.value || ''
  };
}

/** A yes or no asked in a window of the app's own in the new look (`askInApp`), and in
 *  Windows' white box in today's. `options` are the box's. */
function askInLook(message, options, askInApp) {
  if (!isNewUiShown()) return confirm(message, options);
  return askInApp(message, { title: options.title, confirmLabel: options.okLabel, cancelLabel: options.cancelLabel });
}

/** Whether to stop the recording. Nobody clicked for this one, so the app's window
 *  waits its turn. */
function askToStopObs(directory) {
  const S = STRINGS.CAPTURE_CONFIG;
  return askInLook(S.obsOrphanPrompt(directory), {
    title: S.OBS_ORPHAN_TITLE, kind: 'warning', okLabel: S.OBS_ORPHAN_STOP, cancelLabel: S.OBS_ORPHAN_LEAVE,
  }, confirmInTurn);
}

/** Stops the recording into `directory`: the video kept, or null when it had stopped.
 *  The new look's question can wait behind another window, and OBS may be recording
 *  a new take by the time it is answered, so there it looks again first. */
async function stopObsOrphan(directory) {
  if (isNewUiShown()) {
    const now = await obsCheckOrphan(obsSettingsFromForm());
    if (!now?.recording || !now.ours || now.directory !== directory) return null;
  }
  return obsRecoverOrphan(obsSettingsFromForm());
}

/**
 * Offers to stop an OBS recording left running by a previous session.
 *
 * The capture engine stops OBS on every exit path the process lives to run,
 * but a panic (release builds abort rather than unwind), a force-quit and a
 * power cut all leave nothing behind to run anything. OBS simply keeps
 * recording — into a folder only dod-studio would ever name — until the drive
 * fills. This is the only place that can notice.
 *
 * Silent unless there is something to act on: OBS not running is the ordinary
 * answer at startup, and a recording that is not ours is not ours to stop.
 *
 * Asked whatever Configuration's capture mode is: a project captures with its
 * own (#1085), and none is open yet to say the last batch used OBS.
 */
export async function checkObsOrphanOnStartup() {
  const report = await obsCheckOrphan(obsSettingsFromForm()).catch((err) => {
    console.error('OBS orphan check failed:', err);
    return null;
  });
  if (!report?.recording || !report.ours) return;

  const stop = await askToStopObs(report.directory).catch(() => false);
  if (!stop) return;

  await stopObsOrphan(report.directory)
    .then((video) => {
      showToast(
        video
          ? STRINGS.CAPTURE_CONFIG.obsOrphanRecovered(video)
          : STRINGS.CAPTURE_CONFIG.OBS_ORPHAN_GONE,
        'success'
      );
    })
    .catch((err) => {
      console.error('OBS orphan recovery failed:', err);
      showToast(STRINGS.CAPTURE_CONFIG.obsOrphanFailed(err), 'error');
    });
}

export function currentCaptureMode() {
  return document.querySelector('#config-capture-mode')?.value || 'frame_sequence';
}

export function applyCaptureModeUI() {
  const mode = currentCaptureMode();
  const video = mode === 'direct_to_video';
  // The open project may capture another way than Configuration says (#1085):
  // a mode's own settings show while either uses it.
  const modes = [mode, captureModeInEffect() ?? mode];

  // Kept in step rather than read: the backend still accepts `ffmpeg_capture`
  // from older payloads, and leaving it stale would make the two disagree for
  // anything that has not moved to the enum yet.
  const legacy = document.querySelector('#config-ffmpeg-capture');
  if (legacy) legacy.checked = video;

  document.querySelectorAll('.setting-label[data-capture-mode]').forEach((label) => {
    label.classList.toggle('active', (label.dataset.captureMode === 'video') === video);
  });
  // Hidden rather than disabled, in both other modes: frame-sequence mode
  // has its own, unrelated answer to "what codec" — Render Studio's own
  // codec picker, a different set of options (ProRes/DNxHR/H.264) for a
  // different purpose (final delivery, not the capture-time lossless
  // intermediate). OBS mode does not consume this setting today either. If
  // OBS capture grows its own codec choice later (it can already ask for a
  // container in Custom Output mode), this is where that would show — but
  // "will eventually" is not "does now", and showing it today would claim a
  // connection to OBS capture that does not exist yet.
  const codecGroup = document.querySelector('#capture-codec-group');
  if (codecGroup) codecGroup.style.display = modes.includes('direct_to_video') ? '' : 'none';

  // Capture FPS is non-real-time for the other two modes but meaningless for
  // OBS, which has its own separate OBS Capture FPS field below — showing
  // both invites setting the wrong one.
  const captureFpsGroup = document.querySelector('#capture-fps-group');
  if (captureFpsGroup) captureFpsGroup.style.display = modes.every((m) => m === 'obs' || m === 'agr') ? 'none' : '';

  // AGR mode records no video, so Capture FPS gives way to its own rate, which
  // is required there (refreshLaunchGuard blocks Start while it is empty). The
  // placeholder is a hint ("e.g. 30"), not a value: the box stays empty and
  // saves 0, so the settings never hold a number the user did not type.
  const agrFpsGroup = document.querySelector('#agr-fps-group');
  if (agrFpsGroup) agrFpsGroup.style.display = modes.includes('agr') ? '' : 'none';
  const agrFpsInput = document.querySelector('#config-agr-fps');
  if (agrFpsInput) agrFpsInput.placeholder = STRINGS.CAPTURE_CONFIG.AGR_FPS_PLACEHOLDER;

  // The OBS block follows the same rule: hidden rather than disabled,
  // because showing a dead connection form in frame-sequence mode would
  // suggest OBS is involved when it is not.
  const obsGroup = document.querySelector('#obs-settings-group');
  if (obsGroup) obsGroup.style.display = modes.includes('obs') ? '' : 'none';
}

// ── HLAE's own FFmpeg ─────────────────────────────────────────────────────────
// `mirv_movie_ffmpeg` makes HLAE spawn FFmpeg itself, and it does not consult
// the app's FFmpeg setting. It reads the path in an ffmpeg.ini beside it first,
// and only when the ini names none does it use the FFmpeg in its own folder.
// With neither, or an ini naming a file that isn't there, direct-to-video
// capture runs to completion and produces no video, so the state is surfaced
// here rather than discovered after a batch. See docs/direct_to_video_capture.md.
export async function refreshHlaeFfmpegStatus() {
  const statusEl = document.querySelector('#hlae-ffmpeg-status');
  const linkBtn = document.querySelector('#hlae-ffmpeg-link-btn');
  if (!statusEl || !linkBtn) return;

  const hlaePath = document.querySelector('#hlae-path-input')?.value?.trim() || "";
  // hl.exe's folder is where HLAE starts FFmpeg from, so a relative path in
  // the ini is checked against it.
  const hlPath = document.querySelector('#hl-path-input')?.value?.trim() || "";
  const unknown = () => {
    statusEl.textContent = STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_UNKNOWN;
    linkBtn.style.display = 'none';
  };
  if (!hlaePath) return unknown();

  // Passed in so the check can say whether HLAE and Render Studio agree, not
  // just whether HLAE has an answer at all.
  const ffmpegPath =
    document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || "ffmpeg";

  let result;
  try {
    result = await checkHlaeFfmpeg(hlaePath, ffmpegPath, hlPath);
  } catch {
    // Already logged by the bridge. Say nothing rather than assert a state.
    return unknown();
  }

  const line = hlaeFfmpegStatus(result, {
    ffmpegCapture: !!document.querySelector('#config-ffmpeg-capture')?.checked,
    agr: currentCaptureMode() === 'agr',
    override: ffmpegPath,
  });
  if (!line) return unknown();
  statusEl.textContent = line.text;
  // Offered only where it can actually be acted on: never over a bundled
  // binary, and never over an ini that is not ours, which is left alone on
  // purpose. An ini of ours is rewritten, bundled binary or not.
  linkBtn.style.display = line.showLink ? '' : 'none';
}

/**
 * Writes HLAE's ffmpeg.ini so HLAE finds the FFmpeg the app uses. Shared by
 * the Configuration button and the Setup window's FFmpeg step (#599); the
 * status row is refreshed afterwards either way.
 */
export async function linkHlaeToFfmpeg() {
  const hlaePath = document.querySelector('#hlae-path-input')?.value?.trim() || "";
  // Whatever Render Studio was told to use, so both halves of the pipeline
  // encode with the same build. Empty means "system ffmpeg", which the
  // backend resolves to an absolute path — HLAE's ini cannot take a bare
  // command name.
  const ffmpegPath =
    document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || "ffmpeg";
  try {
    let result = await linkHlaeFfmpeg(hlaePath, ffmpegPath);

    // HLAE can live anywhere — zip or installer — so a protected location
    // like Program Files is a real possibility rather than a rare one. Ask
    // before raising the UAC prompt, so the prompt is never a surprise, and
    // say what it is for.
    if (result?.needs_elevation) {
      const agreed = await askInLook(
        STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_ELEVATE_PROMPT(result.ini),
        {
          title: STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_ELEVATE_TITLE,
          okLabel: STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_ELEVATE_CONFIRM
        },
        // At once, over Setup when its FFmpeg step asked: in turn would wait for
        // Setup to close.
        (message, options) => themedConfirm(message, { ...options, replacedAnswer: false })
      );
      // Say so rather than going quiet. Declining is a choice, but a button
      // that does nothing visible reads as a button that failed.
      if (!agreed) {
        showToast(STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_ELEVATE_REFUSED, 'info');
        return;
      }
      result = await linkHlaeFfmpeg(hlaePath, ffmpegPath, true);
    }

    if (result?.ini && !result.needs_elevation) {
      showToast(STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_LINKED_OK(result.ini), 'success');
    }
  } catch {
    // The bridge already toasted the reason, which for a refusal is the
    // point — an existing ini is reported, never replaced.
  } finally {
    await refreshHlaeFfmpegStatus();
  }
}

/**
 * Wires Configuration's path, capture-mode, OBS and HLAE FFmpeg controls.
 * @param {object} app  persistAppSettings() from settings_sync.js
 */
export function initConfigWiring({ persistAppSettings }) {
  wireReviewSettings(persistAppSettings);
  initHookDllPicker();
  // Keep free on the Windows drive (#1430): the space check before a capture
  // counts the Windows drive by it, so it is run again once saved.
  startWindowsDriveKeepFree({ persist: persistAppSettings, onSaved: () => refreshLaunchGuard() });
  // Resumable renders (#1451): read by the backend as each render batch starts.
  startResumableRenders({ persist: persistAppSettings });
  // Colours (#2128): read by the backend as each render starts.
  startRenderColours({ persist: persistAppSettings });
  // Game Folder (#402): its list comes from the folder holding hl.exe, so it
  // is re-read whenever that path changes.
  const gameFolderUi = createGameFolderUi({
    getHlPath: () => document.querySelector('#hl-path-input')?.value?.trim() || '',
    persist: persistAppSettings,
  });
  gameFolderUi.refresh();
  document.querySelector('#hl-path-input')
    ?.addEventListener('change', () => { gameFolderUi.refresh(); });
  // The Half-Life Executable's install list (#931); it re-lists on the
  // field's change event itself.
  const installPicker = createInstallPicker({ persist: persistAppSettings });
  installPicker.refresh();
  // Menu size (#985): what's in this install's addon folder, so it is read
  // again for another hl.exe or game folder.
  const menuScale = createMenuScaleSetting({
    getHlPath: () => document.querySelector('#hl-path-input')?.value?.trim() || '',
    getGameFolder,
  });
  menuScale.refresh();
  document.querySelector('#hl-path-input')
    ?.addEventListener('change', () => { menuScale.refresh(); });
  // The Half-Life Executable's movie-copy note depends on the game folder too.
  document.querySelector('#config-game-folder')
    ?.addEventListener('change', () => { refreshPathWarnings(); menuScale.refresh(); });

  const hlaeBrowseBtn = document.querySelector('#hlae-browse-btn');
  if (hlaeBrowseBtn) {
    hlaeBrowseBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'config.hlae',
          current: document.querySelector('#hlae-path-input')?.value?.trim(),
          multiple: false,
          filters: [{ name: STRINGS.MAIN.EXECUTABLE_FILTER_NAME, extensions: ['exe'] }],
          title: STRINGS.MAIN.SELECT_HLAE_EXE_TITLE
        });
        if (selected) {
          const path = Array.isArray(selected) ? selected[0] : selected;
          const inputEl = document.querySelector('#hlae-path-input');
          if (inputEl) inputEl.value = path;
          await persistAppSettings();
          await refreshHlaeFfmpegStatus();
          await refreshPathWarnings();
        }
      } catch (err) {
        console.error("Error selecting HLAE executable:", err);
      }
    });
  }

  // Typing a path by hand is the other way in, so re-check on blur/Enter as
  // well as after the picker. The FFmpeg override matters too: it does not
  // change what HLAE points at, which is exactly why a change there can leave
  // the two pointed at different builds without anything saying so. Half-Life
  // is in the list too: a relative ini path is resolved against its folder.
  for (const id of HLAE_FFMPEG_INPUTS) {
    document.querySelector(id)
      ?.addEventListener('change', () => { refreshHlaeFfmpegStatus(); });
  }
  // Every path field.
  //
  // These also persist on change (blur/Enter), not only via their Browse
  // buttons and the save-on-close in onCloseRequested. A path typed by hand
  // into a field whose picker was never used survived only until the app next
  // exited *cleanly* — and during development the app is routinely killed and
  // rebuilt instead, which skips onCloseRequested entirely. The GoldSrc Hooks
  // DLL path is the field where that bites hardest: losing it silently
  // un-injects the companion DLL on the next run (see build_hlae_process).
  for (const [input] of PATH_FIELDS) {
    document.querySelector(input)
      ?.addEventListener('change', () => { refreshPathWarnings(); persistAppSettings(); });
  }
  refreshPathWarnings();

  // Toggling capture-to-video changes what the row above needs to say: with it
  // on, "HLAE has no FFmpeg" stops being a note about an unused feature and
  // becomes the reason the next batch will record nothing.
  document.querySelector('#config-ffmpeg-capture')
    ?.addEventListener('change', () => {
      applyCaptureModeUI();
      refreshHlaeFfmpegStatus();
    });
  // The mode selector is the authority. It keeps the legacy checkbox in step
  // and then fires its 'change', so persistence and the HLAE FFmpeg status row
  // — both of which already hang off that event — keep working unchanged.
  document.querySelector('#config-capture-mode')
    ?.addEventListener('change', () => {
      applyCaptureModeUI();
      const legacy = document.querySelector('#config-ffmpeg-capture');
      if (legacy) legacy.dispatchEvent(new Event('change', { bubbles: true }));
      // Deliberately no auto-check here: OBS is not expected to already be
      // open just because the user switched into OBS mode, and warning about
      // that on every switch was pure noise. Test Connection covers the
      // manual case; Start Capture Batch runs the real pre-flight (and
      // launches/retries OBS itself) right before it matters.
    });
  applyCaptureModeUI();
  onSettingsInEffectChange(applyCaptureModeUI);

  document.querySelector('#obs-test-btn')?.addEventListener('click', () => runObsConnectionTest());
  startObsSetupWarnings();

  const obsBrowseBtn = document.querySelector('#obs-browse-btn');
  if (obsBrowseBtn) {
    obsBrowseBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'config.obs',
          current: document.querySelector('#config-obs-exe-path')?.value?.trim(),
          multiple: false,
          filters: [{ name: STRINGS.MAIN.EXECUTABLE_FILTER_NAME, extensions: ['exe'] }],
          title: STRINGS.MAIN.SELECT_OBS_EXE_TITLE
        });
        if (selected) {
          const path = Array.isArray(selected) ? selected[0] : selected;
          const inputEl = document.querySelector('#config-obs-exe-path');
          if (inputEl) inputEl.value = path;
          await persistAppSettings();
        }
      } catch (err) {
        console.error("Error selecting OBS executable:", err);
      }
    });
  }

  const obsLaunchBtn = document.querySelector('#obs-launch-btn');
  if (obsLaunchBtn) {
    obsLaunchBtn.addEventListener('click', async () => {
      const label = obsLaunchBtn.textContent;
      obsLaunchBtn.disabled = true;
      obsLaunchBtn.textContent = STRINGS.CAPTURE_CONFIG.OBS_LAUNCHING;
      try {
        await launchObs();
      } catch (err) {
        showToast(STRINGS.CAPTURE_CONFIG.obsLaunchFailed(err), 'error');
      } finally {
        obsLaunchBtn.disabled = false;
        obsLaunchBtn.textContent = label;
      }
    });
  }

  const hlaeFfmpegLinkBtn = document.querySelector('#hlae-ffmpeg-link-btn');
  if (hlaeFfmpegLinkBtn) {
    hlaeFfmpegLinkBtn.addEventListener('click', async () => {
      hlaeFfmpegLinkBtn.disabled = true;
      try {
        await linkHlaeToFfmpeg();
      } finally {
        hlaeFfmpegLinkBtn.disabled = false;
      }
    });
  }

  const hlBrowseBtn = document.querySelector('#hl-browse-btn');
  if (hlBrowseBtn) {
    hlBrowseBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'config.hl',
          current: document.querySelector('#hl-path-input')?.value?.trim(),
          multiple: false,
          filters: [{ name: STRINGS.MAIN.EXECUTABLE_FILTER_NAME, extensions: ['exe'] }],
          title: STRINGS.MAIN.SELECT_HL_EXE_TITLE
        });
        if (selected) {
          const path = Array.isArray(selected) ? selected[0] : selected;
          const inputEl = document.querySelector('#hl-path-input');
          if (!inputEl) return;
          inputEl.value = path;
          // As an install picked from the list does (install_picker.js): the
          // change event saves, re-checks the path, re-lists the Game Folder
          // and the installs, and refreshes every other hl.exe reader
          // (menu size, entity-limit marks, the engine build warning).
          inputEl.dispatchEvent(new Event('change'));
        }
      } catch (err) {
        console.error("Error selecting Half-Life executable:", err);
      }
    });
  }

  const ffmpegBrowseBtn = document.querySelector('#ffmpeg-browse-btn');
  if (ffmpegBrowseBtn) {
    ffmpegBrowseBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'config.ffmpeg',
          current: document.querySelector('#ffmpeg-override-path-input')?.value?.trim(),
          multiple: false,
          filters: [{ name: STRINGS.MAIN.EXECUTABLE_FILTER_NAME, extensions: ['exe'] }],
          title: STRINGS.MAIN.SELECT_FFMPEG_EXE_TITLE
        });
        if (selected) {
          const path = Array.isArray(selected) ? selected[0] : selected;
          const inputEl = document.querySelector('#ffmpeg-override-path-input');
          if (inputEl) inputEl.value = path;
          await persistAppSettings();
          // Picking a different FFmpeg does not move what HLAE points at, which
          // is precisely why the row below has to be re-checked: that is how
          // the two end up on different builds without anything saying so.
          await refreshHlaeFfmpegStatus();
          await refreshPathWarnings();
        }
      } catch (err) {
        console.error("Error selecting FFmpeg executable:", err);
      }
    });
  }

  const goldsrcHooksBrowseBtn = document.querySelector('#goldsrc-hooks-browse-btn');
  if (goldsrcHooksBrowseBtn) {
    goldsrcHooksBrowseBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'config.hook_dll',
          current: document.querySelector('#goldsrc-hooks-dll-path-input')?.value?.trim(),
          multiple: false,
          filters: [{ name: STRINGS.MAIN.DLL_FILTER_NAME, extensions: ['dll'] }],
          title: STRINGS.MAIN.SELECT_GOLDSRC_HOOKS_DLL_TITLE
        });
        if (selected) {
          const path = Array.isArray(selected) ? selected[0] : selected;
          const inputEl = document.querySelector('#goldsrc-hooks-dll-path-input');
          if (inputEl) inputEl.value = path;
          await persistAppSettings();
          await refreshHookDllPicker();
        }
      } catch (err) {
        console.error("Error selecting dodstudio_goldsrc_hooks.dll:", err);
      }
    });
  }
  // Clearing the field in a release build hides the row again.
  document.querySelector('#goldsrc-hooks-dll-path-input')
    ?.addEventListener('change', () => { refreshHookDllRow(); });
}
