// nvenc_sessions.js
// The warning that more NVENC renders at once than a consumer GeForce card
// allows will fail. Its session limit is unlocked on Quadro and RTX 40-series
// cards but commonly 3-5 on consumer GeForce cards, and going over it doesn't
// fail up front: it surfaces as an opaque FFmpeg error in a job's log. So
// the warning comes early, for the Render tab's codec and for each Finish
// Clips codec (#1853), and the choice stays the user's.
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { finishCodecFor } from './finish_clips.js';

/** The `RenderCodec` ids that encode on an NVIDIA card's NVENC. */
export const NVENC_CODECS = Object.freeze(['h264_nvenc', 'hevc_nvenc']);

/** Renders at once that every NVENC card allows. */
export const NVENC_SAFE_SESSIONS = 3;

/** Whether `codec` (a `RenderCodec` id) encodes on NVENC. */
export function isNvencCodec(codec) {
  return NVENC_CODECS.includes(codec);
}

/**
 * The warning for `maxConcurrent` renders at once when any of `codecs` is an
 * NVENC choice, or '' when there is nothing to warn about.
 */
export function nvencSessionWarning(codecs, maxConcurrent) {
  if (!(maxConcurrent > NVENC_SAFE_SESSIONS)) return '';
  return codecs.some(isNvencCodec) ? STRINGS.RENDER.nvencWarning(maxConcurrent) : '';
}

/**
 * The codecs a render can use from the page: the Render tab's, and, when
 * "When a batch finishes" is set to finish clips, each capture mode's
 * finish codec as `finishCodecFor` resolves it.
 */
export function codecsInUse({ renderCodec, finishEnabled, finish }) {
  const used = [renderCodec];
  if (finishEnabled) {
    for (const mode of ['obs', 'direct_to_video', 'frames']) {
      used.push(finishCodecFor(mode, { ...finish, renderCodec }).codec);
    }
  }
  return used;
}

/** Reads the codec pickers and "Max Concurrent Renders" from the page. */
function readPage() {
  const value = (sel) => document.querySelector(sel)?.value || '';
  return {
    codecs: codecsInUse({
      renderCodec: value('#render-codec-select'),
      finishEnabled: value('#config-finish-clips') === 'finish',
      finish: {
        obs: value('#config-finish-codec-obs'),
        video: value('#config-finish-codec-video'),
        frames: value('#config-finish-codec-frames'),
      },
    }),
    maxConcurrent: parseInt(value('#render-max-concurrent-input'), 10) || 0,
  };
}

/** Shows the warning as a toast when the page's settings call for one. */
export function checkNvencSessions() {
  const { codecs, maxConcurrent } = readPage();
  const warning = nvencSessionWarning(codecs, maxConcurrent);
  if (warning) showToast(warning, 'warning', 6000);
}

/** Checks whenever a codec picker, the finish switch or the count changes. */
export function startNvencSessionWarning() {
  for (const sel of [
    '#render-codec-select',
    '#render-max-concurrent-input',
    '#config-finish-clips',
    '#config-finish-codec-obs',
    '#config-finish-codec-video',
    '#config-finish-codec-frames',
  ]) {
    document.querySelector(sel)?.addEventListener('change', checkNvencSessions);
  }
}
