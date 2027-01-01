// nvenc_sessions.js
// The warning that more NVENC renders at once than a consumer GeForce card
// allows will fail. Its session limit is unlocked on Quadro and RTX 40-series
// cards but commonly 3-5 on consumer GeForce cards, and going over it doesn't
// fail up front: it surfaces as a failed row (#1853). So the warning comes
// early: once when a setting change first calls for it, and each time a
// batch that would use NVENC is queued (Start Render Batch, Finish Clips),
// each for its own codecs only. The choice stays the user's.
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';

/** The `RenderCodec` ids that encode on an NVIDIA card's NVENC. */
export const NVENC_CODECS = Object.freeze(['h264_nvenc', 'hevc_nvenc']);

/** Renders at once that every NVENC card allows. */
const NVENC_SAFE_SESSIONS = 3;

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

/** Shows the warning for a batch about to be queued with `codecs`. */
export function warnNvencSessions(codecs, maxConcurrent) {
  const warning = nvencSessionWarning(codecs, maxConcurrent);
  if (warning) showToast(warning, 'warning', 6000);
}

/**
 * A checker for setting changes: `check(codecs, maxConcurrent)` calls
 * `show(warning)` only when the warning goes from none to some, so changing
 * an unrelated picker while it holds does not show it again.
 */
export function createChangeWarner(show) {
  let shown = '';
  return (codecs, maxConcurrent) => {
    const warning = nvencSessionWarning(codecs, maxConcurrent);
    if (warning && !shown) show(warning);
    shown = warning;
  };
}

/**
 * Checks whenever a codec picker, the finish switch or the count changes.
 * `finishCodecs()` gives the Finish Clips codecs in use ([] while finishing
 * is off).
 */
export function startNvencSessionWarning({ finishCodecs = () => [] } = {}) {
  const check = createChangeWarner((warning) => showToast(warning, 'warning', 6000));
  const onChange = () => {
    const value = (sel) => document.querySelector(sel)?.value || '';
    check(
      [value('#render-codec-select'), ...finishCodecs()],
      parseInt(value('#render-max-concurrent-input'), 10) || 0,
    );
  };
  for (const sel of [
    '#render-codec-select',
    '#render-max-concurrent-input',
    '#config-finish-clips',
    '#config-finish-codec-obs',
    '#config-finish-codec-video',
    '#config-finish-codec-frames',
  ]) {
    document.querySelector(sel)?.addEventListener('change', onChange);
  }
}
