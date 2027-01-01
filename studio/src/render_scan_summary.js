// render_scan_summary.js
// What Scan for Takes says once it has merged into the queue (#772): how
// many takes are new, how many rows were refreshed, how many are gone, and
// which refusal is not about the folders. `summary` is the backend's
// ScanMergeSummary. Pure.

import { STRINGS } from './strings.js';
import { JOB_STATUS } from './render_jobs.js';
import { queueIsClearing } from './render_clear_refusals.js';

/**
 * `{ toast, level, atFolders, status, statusState }` for a scan that failed.
 * A folder problem is an error, also shown at the folder field (`atFolders`),
 * with the status line in the error colour (`statusState`). Clear Queue's
 * refusal is a warning in its own words, with its own status line in the
 * plain colour, as nothing is wrong with the folders.
 */
export function scanFailureMessage(err) {
  // Clear Queue stopping the batch (#1881): nothing is wrong with the folders.
  if (queueIsClearing(err)) {
    return {
      toast: String(err?.message || err),
      level: 'warning',
      atFolders: false,
      status: STRINGS.RENDER.STATUS_SCAN_REFUSED_CLEARING,
      statusState: null,
    };
  }
  return {
    toast: STRINGS.RENDER.scanDirError(err),
    level: 'error',
    atFolders: true,
    status: STRINGS.RENDER.STATUS_SCAN_FAILED,
    statusState: JOB_STATUS.ERROR,
  };
}

/**
 * `{ toast, level, status }` for a finished scan. Nothing found and nothing
 * changed says no takes were detected; a queued render dropped because its
 * take folder is gone is a warning, since that render won't happen now.
 * Clips left out because a capture still records them are said after the
 * rest, so nobody looks for them in the list.
 */
export function scanMergeMessage(summary) {
  const R = STRINGS.RENDER;
  const { recording = 0 } = summary || {};
  const changes = scanChangesMessage(summary);
  if (recording === 0) return changes;
  const still = R.scanStillRecording(recording);
  // "No render takes detected" would be wrong: there is one, not done yet.
  const foundNone = changes.toast === R.NO_RENDER_TAKES_DETECTED;
  return { ...changes, toast: foundNone ? still : `${changes.toast} ${still}` };
}

function scanChangesMessage(summary) {
  const R = STRINGS.RENDER;
  const { total = 0, added = 0, refreshed = 0, gone = 0, gone_queued: goneQueued = 0, out_of_reach: outOfReach = 0 } = summary || {};
  const parts = [];
  if (added > 0) parts.push(R.scanNewTakes(added));
  if (refreshed > 0) parts.push(R.scanRefreshed(refreshed));
  if (gone > 0) parts.push(R.scanGone(gone, goneQueued));
  if (outOfReach > 0) parts.push(R.scanOutOfReach(outOfReach));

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
