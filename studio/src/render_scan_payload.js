// render_scan_payload.js
// What the Render tab's settings send to `queue_render_batch` for some folders: all the
// capture folders for Scan for Takes (render_pane.js), or the takes of a few clips for
// the new look's Clips page (render_takes.js).

import { clipNamesForTakes, maxNameLength } from './clip_name.js';
import { clipNameTemplateErrors, getClipNameTemplate } from './clip_name_ui.js';
import { setFieldError } from './field_error.js';
import { warnNvencSessions } from './nvenc_sessions.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const box = (selector) => document.querySelector(selector);

/** The Render tab's chosen codec, defaulting like the select's own first option. */
export function getSelectedCodec() {
  return box('#render-codec-select')?.value || 'prores_422';
}

/** The FFmpeg args typed for the Custom codec, if any. */
export function getCustomCodecArgs() {
  return box('#render-custom-codec-input')?.value?.trim() || '';
}

/** The Source FPS box: the rate a take that doesn't say its own is read at, by its
 *  render, its pictures and its checks alike. An empty box is 300. */
export const sourceFps = () => parseInt(box('#render-fps-input')?.value, 10) || 300;

/**
 * The payload that looks for takes in `directories` and queues them with the settings
 * the page shows, or null when a setting has to be put right first, which it says at the
 * setting and in a toast.
 * @param {string[]} directories
 * @param {object} project  exportDirs, and what names the clips: takeIndex, demos, projectTeams
 */
export function scanPayload(directories, { exportDirs, takeIndex, demos, projectTeams }) {
  const codec = getSelectedCodec();
  const customArgs = getCustomCodecArgs();
  if (codec === 'custom' && !customArgs) {
    setFieldError(box('#render-custom-codec-input'), STRINGS.RENDER.CUSTOM_CODEC_ARGS_REQUIRED);
    showToast(STRINGS.RENDER.CUSTOM_CODEC_ARGS_REQUIRED, 'error');
    return null;
  }
  const maxConcurrent = Math.min(8, Math.max(1, parseInt(box('#render-max-concurrent-input')?.value, 10) || 2));
  warnNvencSessions([codec], maxConcurrent);
  // #441: a bad template is caught here, before anything is queued, not
  // halfway through a batch.
  const templateErrors = clipNameTemplateErrors();
  if (templateErrors.length) {
    showToast(STRINGS.CLIP_NAME.renderTemplateInvalid(templateErrors[0]), 'error');
    return null;
  }
  return {
    render_directories: directories,
    codec,
    custom_codec_args: customArgs,
    fps: sourceFps(),
    // FFmpeg override is shared with the capture config panel.
    ffmpeg_path: box('#ffmpeg-override-path-input')?.value?.trim() || null,
    export_directories: exportDirs,
    max_concurrent_renders: maxConcurrent,
    clip_names: clipNamesForTakes(takeIndex, demos, getClipNameTemplate(), { maxLength: maxNameLength(exportDirs), projectTeams }),
  };
}
