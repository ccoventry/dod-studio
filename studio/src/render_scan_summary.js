// render_scan_summary.js
// What Scan for Takes says once it has merged into the queue (#772): how
// many takes are new, how many rows were refreshed, how many are gone, and
// which refusal is not about the folders. `summary` is the backend's
// ScanMergeSummary. Pure.

import { STRINGS } from './strings.js';

/**
 * Whether a scan was refused because Clear Queue is stopping the render
 * batch (#1881): nothing is wrong with the folders then, so the error is not
 * shown at the folder field. Matches `RENDER_QUEUE_CLEARING`'s first words
 * (`studio/src-tauri/src/messages.rs`, whose test keeps them).
 */
function queueIsClearing(err) {
  return /^clear queue is stopping the render batch/i.test(String(err?.message || err || ''));
}

/**
 * `{ toast, level, atFolders }` for a scan that failed: a folder problem is
 * an error also shown at the folder field (`atFolders`); Clear Queue's
 * refusal is a warning in its own words, as nothing is wrong with them.
 */
export function scanFailureMessage(err) {
  if (queueIsClearing(err)) {
    return { toast: String(err?.message || err), level: 'warning', atFolders: false };
  }
  return { toast: STRINGS.RENDER.scanDirError(err), level: 'error', atFolders: true };
}

/**
 * `{ toast, level, status }` for a finished scan. Nothing found and nothing
 * changed says no takes were detected; a queued render dropped because its
 * take folder is gone is a warning, since that render won't happen now.
 */
export function scanMergeMessage(summary) {
  const R = STRINGS.RENDER;
  const { total = 0, added = 0, refreshed = 0, gone = 0, gone_queued: goneQueued = 0 } = summary || {};
  const parts = [];
  if (added > 0) parts.push(R.scanNewTakes(added));
  if (refreshed > 0) parts.push(R.scanRefreshed(refreshed));
  if (gone > 0) parts.push(R.scanGone(gone, goneQueued));

  if (parts.length === 0) {
    if (total === 0) {
      return {
        toast: R.NO_RENDER_TAKES_DETECTED,
        level: 'info',
        status: STRINGS.MAIN.statusGeneric(R.NO_RENDER_TAKES_DETECTED),
      };
    }
    return { toast: R.SCAN_NO_CHANGES, level: 'info', status: R.STATUS_SCAN_NO_CHANGES };
  }
  const text = parts.join(', ');
  let level = 'info';
  if (goneQueued > 0) level = 'warning';
  else if (added > 0 || refreshed > 0) level = 'success';
  return { toast: R.scanMergedToast(text), level, status: R.scanMergedStatus(text) };
}
