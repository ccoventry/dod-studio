// capture_in_effect.js
// The capture settings a batch started now uses (#1085): Configuration's
// fields with the open project's values over them (project_settings.js's
// effectiveSettings). The launch guard, the setup strip and the batch payload
// read them here (captureSettingsInEffect), and so do Start's checks.
// So Start never launches OBS for a project that captures frames, never skips
// OBS's pre-flight for one that captures with OBS, and the OBS check sets OBS
// up at the size and rate the batch records at.

import { effectiveSetting, effectiveSettings } from './project_settings.js';
import { numberField } from './number_field.js';
import { readKillGaps } from './kill_gaps_setting.js';

const rate = (selector, fallback) => numberField(selector, fallback, { integer: true, positive: true });

/**
 * The capture settings in effect, under the settings file's names.
 * `fallbackFps` and `fallbackLead` stand in for a blank Capture FPS and a
 * blank Start Lead or Stop Trail (each caller has its own). `also`: more of
 * the form's values to put the project's over, such as the command lists
 * (`init_commands`) or the capture folders (`target_drives`).
 */
export function captureSettingsInEffect({ fallbackFps, fallbackLead = 5.0, ...also }) {
  return effectiveSettings({
    capture_mode: document.querySelector('#config-capture-mode')?.value || 'frame_sequence',
    resolution_width: rate('#config-res-width', 1280),
    resolution_height: rate('#config-res-height', 720),
    capture_fps: rate('#config-capture-fps', fallbackFps),
    obs_capture_fps: rate('#config-obs-capture-fps', 120),
    // Empty is 0, which Start refuses in AGR mode, and so does the backend.
    agr_fps: rate('#config-agr-fps', 0),
    record_start_lead: numberField('#config-record-start-lead', fallbackLead),
    record_stop_trail: numberField('#config-record-stop-trail', fallbackLead),
    kill_gaps: readKillGaps(),
    ...also,
  });
}

/** Stop Trail in effect: the seconds a take runs past its last kill. */
export function stopTrailInEffect() {
  return effectiveSetting('record_stop_trail', numberField('#config-record-stop-trail', 5.0));
}

/** The capture mode a batch started now uses. */
export function captureModeInEffect() {
  return effectiveSettings({ capture_mode: document.querySelector('#config-capture-mode')?.value }).capture_mode;
}

/** Whether a batch's clips are finished once it ends ("When a batch finishes", #440). */
export function finishAfterBatchInEffect() {
  return effectiveSetting('finish_clips_after_batch', document.querySelector('#config-finish-clips')?.value === 'finish');
}

/** The game size and OBS frame rate a batch started now uses, as the OBS
 *  check takes them: `{ gameWidth, gameHeight, obsCaptureFps }`. */
export function obsSizeAndRateInEffect() {
  const own = effectiveSettings({
    resolution_width: rate('#config-res-width', 1280),
    resolution_height: rate('#config-res-height', 720),
    obs_capture_fps: rate('#config-obs-capture-fps', 120),
  });
  return { gameWidth: own.resolution_width, gameHeight: own.resolution_height, obsCaptureFps: own.obs_capture_fps };
}
