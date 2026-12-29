// capture_field_errors.js
// Puts the reason Start Capture is blocked on the Configuration field that
// causes it (#25): a blank hl.exe or hlae.exe path, no Capture Output folder,
// an odd Width or Height.
// Start is on the Capture tab and the fields are on Configuration, so the
// banner and toasts stay; this is what the user finds when they go there.

import { STRINGS } from './strings.js';
import { setFieldError, clearFieldError } from './field_error.js';

/** Whether most codecs refuse to render a video with a side of `n` pixels: the
 *  ProRes 422 choices take no odd width, H.264 no odd width or height (Ut Video
 *  and ProRes 4444 take both). AGR records no picture, so its size never matters. */
const isOddSide = (captureMode, n) => captureMode !== 'agr' && n % 2 === 1;

/** Whether a batch at this size would capture clips most codecs can't render. */
export function hasOddSize({ captureMode, width, height }) {
  return isOddSide(captureMode, width) || isOddSide(captureMode, height);
}

/**
 * The reason for each field, '' when that field is fine.
 * AGR FPS counts only in AGR mode (no default stands in for it there); the
 * other modes ignore the box.
 * @param {{ hlPath: string, hlaePath: string, driveCount: number, captureMode?: string, agrFps?: number, width?: number, height?: number }} s
 */
export function captureFieldProblems({ hlPath, hlaePath, driveCount, captureMode, agrFps, width, height }) {
  const F = STRINGS.CAPTURE_FIELDS;
  const sideProblem = (n) => (isOddSide(captureMode, n) ? F.oddSide(n) : '');
  return {
    hl: hlPath?.trim() ? '' : F.HL_PATH_EMPTY,
    hlae: hlaePath?.trim() ? '' : F.HLAE_PATH_EMPTY,
    drive: driveCount > 0 ? '' : F.OUTPUT_DIR_EMPTY,
    agr: captureMode === 'agr' && !(Number.isFinite(agrFps) && agrFps > 0) ? F.AGR_FPS_EMPTY : '',
    width: sideProblem(width),
    height: sideProblem(height),
  };
}

// The hl.exe path input is hidden (the install list sets it), so the mark
// goes on the visible list.
const FIELDS = [
  ['hl', '#hl-install-choice', null],
  ['hlae', '#hlae-path-input', null],
  ['drive', '#drive-path-input', '#target-drive-list'],
  ['agr', '#config-agr-fps', null],
  ['width', '#config-res-width', null],
  ['height', '#config-res-height', null],
];

/**
 * Marks or clears the capture fields from the current form. Only touches a
 * mark this module set, so the Render tab's own error on the same folder field
 * is left alone.
 * @param {Parameters<typeof captureFieldProblems>[0]} setup without a
 *   captureMode, the marks that go by it (AGR FPS, the size) stay as they are
 * @param {boolean} show false clears our marks (nothing is being captured yet)
 */
export function syncCaptureFieldErrors(setup, show = true) {
  const problems = captureFieldProblems(setup);
  for (const [key, selector] of FIELDS) {
    if (setup.captureMode === undefined && ['agr', 'width', 'height'].includes(key)) continue;
    const input = document.querySelector(selector);
    if (!input) continue;
    const message = show ? problems[key] : '';
    if (message) {
      setFieldError(input, message, { autoClear: false });
      input.dataset.captureFieldError = '1';
    } else if (input.dataset.captureFieldError) {
      clearFieldError(input);
      delete input.dataset.captureFieldError;
    }
  }
}
