// clip_name_log.js
// Writes what clip-name building changed to the activity log (#1739): one
// line per render batch with counts, never one per clip. Callers that name a
// batch's takes import `clipNamesForTakes` from here instead of clip_name.js.

import { logFrontendEvent } from './ipc_bridge.js';
import { clipNamesForTakes as buildClipNamesForTakes, maxNameLength } from './clip_name.js';
import { STRINGS } from './strings.js';

export { maxNameLength };

/** Logs how many names were changed: the report `clipNamesForTakes` hands to `onReport`. */
export function logClipNameReport({ total, folded, fellBack }, log = logFrontendEvent) {
  if (folded > 0) log(STRINGS.CLIP_NAME.foldedLog(folded, total));
  if (fellBack > 0) log(STRINGS.CLIP_NAME.fellBackLog(fellBack));
}

/** `clipNamesForTakes` that logs what it changed, once per call. */
export function clipNamesForTakes(takeIndex, demos, template, options = {}, log = logFrontendEvent) {
  return buildClipNamesForTakes(takeIndex, demos, template, {
    ...options,
    onReport: (report) => logClipNameReport(report, log),
  });
}
