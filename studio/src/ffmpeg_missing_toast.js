// ffmpeg_missing_toast.js
// The warning toast for a picked FFmpeg that is not there (#1658): the backend
// sends `render_ffmpeg_missing` once per distinct setting, and the toast stays
// long enough to read a path.
import { STRINGS } from './strings.js';

export const FFMPEG_MISSING_TOAST_MS = 8000;

/** @param {{listen: Function, showToast: Function, strings?: object}} deps */
export function listenFfmpegMissing({ listen, showToast, strings = STRINGS.RENDER }) {
  return listen('render_ffmpeg_missing', (event) => {
    showToast(
      strings.ffmpegPickMissing(event.payload?.picked, event.payload?.using),
      'warning',
      FFMPEG_MISSING_TOAST_MS,
    );
  }).catch((err) => console.error('Failed to register render_ffmpeg_missing listener:', err));
}
