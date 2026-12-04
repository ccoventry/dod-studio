// map_download_error.js
// Reads the error `download_map` rejects with (`MapDownloadError`, #1650): the
// banner tells a Cancel from a failure by the error's own `cancelled`, never
// by its own flag, so a failure at the moment of a cancel is still reported.

/** True when the user's Cancel ended the download. */
export function isCancelledDownload(err) {
  return Boolean(err && typeof err === 'object' && err.cancelled === true);
}

/** The text to show for a failed download: the error's message, or the
 *  rejection itself when it is plain text (an IPC failure). */
export function downloadErrorText(err) {
  if (err && typeof err === 'object' && typeof err.message === 'string') return err.message;
  return String(err);
}
