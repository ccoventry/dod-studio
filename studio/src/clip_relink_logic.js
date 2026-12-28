// clip_relink_logic.js
//
// The pure part of Find Moved Videos (#1442): what the backend is asked to
// find, how its report updates the project's record of its renders
// (take_renders.js), what the bar and the toast say, and the list of the
// videos still not found (#1866).

import { STRINGS } from './strings.js';
import { relocateRender } from './take_renders.js';
import { fileNameOf, folderOf, shortFolder, driveLabel } from './path_display.js';
import { counted } from './plural.js';

/** Whether a report entry says its video wasn't found anywhere: missing, or
 *  no path, but not a render a later one replaced. */
function isNotFound(found) {
  if (found?.found_by === 'superseded') return false;
  return !found || found.found_by === 'missing' || !found.path;
}

/**
 * The backend request for `videos` (`projectRenderedVideos` order): each
 * render's tag parts (take key, start, stream) and what the project knows of
 * its file.
 */
export function clipsToFind(videos) {
  return (videos || []).map((video) => ({
    take_key: video.takeKey,
    started_unix_ms: video.started_unix_ms,
    stream: video.stream,
    output_path: video.output_path || '',
    output_size_bytes: Number.isFinite(video.output_size_bytes) ? video.output_size_bytes : null,
    content_hash: video.content_hash || null,
  }));
}

/**
 * Writes `report` (same order as `videos`) into the project's record: each
 * found video's path, size and fingerprint. Returns `{ moved, notFound,
 * superseded, changed }`: videos found somewhere new, videos not found
 * anywhere, older renders whose file a later render of the same take
 * replaced (left as they are, not counted as not found), and records that
 * changed (a fingerprint taken in place counts, so the project keeps it).
 */
export function applyRelinkReport(takeIndex, videos, report) {
  const result = { moved: 0, notFound: 0, superseded: 0, changed: 0 };
  (videos || []).forEach((video, i) => {
    const found = report?.clips?.[i];
    if (found?.found_by === 'superseded') {
      result.superseded += 1;
      return;
    }
    if (isNotFound(found)) {
      result.notFound += 1;
      return;
    }
    if (found.found_by !== 'in_place') result.moved += 1;
    const changed = relocateRender(takeIndex, video.takeKey, video, {
      output_path: found.path,
      output_size_bytes: found.size_bytes,
      content_hash: found.content_hash,
    });
    if (changed) result.changed += 1;
  });
  return result;
}

/** The bar and line for a `clip_relink_progress` event. */
export function relinkProgressView(event) {
  const done = Math.max(0, Number(event?.done) || 0);
  const total = Math.max(0, Number(event?.total) || 0);
  const pct = total > 0 ? Math.round((Math.min(done, total) / total) * 100) : 0;
  if (event?.step === 'listing') {
    return { pct: 0, indeterminate: true, text: STRINGS.RENDER.findMovedListing(done) };
  }
  const n = Math.min(done + 1, total);
  if (event?.step === 'checking') {
    return { pct, indeterminate: false, text: STRINGS.RENDER.findMovedChecking(n, total) };
  }
  return { pct, indeterminate: false, text: STRINGS.RENDER.findMovedTagging(n, total) };
}

/** The activity-log line for what the scan changed in the project. */
export function relinkAppliedLine({ moved, notFound, superseded = 0, changed }, total) {
  return `[clip-relink] project updated: ${moved} of ${counted(total, 'video', 'videos')} found in a new place, ${notFound} not found, ${superseded} replaced by a later render, ${counted(changed, 'record', 'records')} changed`;
}

/** The result toast's numbers (`findMovedDone`'s): videos a later render
 *  replaced don't count toward the total. */
export function relinkResultSummary(counts, total, report) {
  return {
    moved: counts.moved,
    notFound: counts.notFound,
    total: total - counts.superseded,
    complete: report?.search_complete !== false,
    cloudSkipped: Number(report?.cloud_files_skipped) || 0,
    cancelled: !!report?.cancelled,
  };
}

/** The videos of `videos` that `report` (same order) found nowhere, the ones
 *  `applyRelinkReport` counts as not found, in the same order. */
export function videosNotFound(videos, report) {
  return (videos || []).filter((_video, i) => isNotFound(report?.clips?.[i]));
}

/** One video's lines in the list of videos still not found: its file name,
 *  the folder it was last in, shortened to the drive and the last folders,
 *  and the full path for the hover text. */
export function notFoundEntry(video) {
  const path = video?.output_path || '';
  return {
    primary: fileNameOf(path),
    secondary: STRINGS.RENDER.findMovedLastIn(shortFolder(folderOf(path))),
    title: path,
  };
}

/** How many of `videos` were last on each drive, most first (then by
 *  name): `[{ drive, count }]`. A path with no drive is left out. */
export function notFoundDrives(videos) {
  const counts = new Map();
  (videos || []).forEach((video) => {
    const drive = driveLabel(video?.output_path);
    if (drive) counts.set(drive, (counts.get(drive) || 0) + 1);
  });
  return [...counts].map(([drive, count]) => ({ drive, count }))
    .sort((a, b) => b.count - a.count || (a.drive < b.drive ? -1 : Number(a.drive > b.drive)));
}
