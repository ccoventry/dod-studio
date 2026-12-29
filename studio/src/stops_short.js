// stops_short.js
// The mark on a finished render whose video ends before its take does: FFmpeg
// stops at the first frame it can't read (a HUD video goes on, its HUD
// still). The take's history says so on the attempt (`stops_short`), so the
// mark is there again after a restart; take cleanup leaves the take alone, so
// the tooltip says that too.
import { appendMark } from './partial_take.js';
import { JOB_STATUS } from './render_jobs.js';
import { STRINGS } from './strings.js';
import { isHudRender } from './take_renders.js';

/** The mark for a finished row whose video stops short, `{ label, title }`, or `null`. */
export function stopsShortMark(job) {
  if (job?.status !== JOB_STATUS.FINISHED || !job.output_path) return null;
  const render = (job.history || []).findLast((h) => h.output_path === job.output_path);
  if (!render?.stops_short) return null;
  const R = STRINGS.RENDER;
  const says = isHudRender(render) ? R.hudStopsShortTitle : R.stopsShortTitle;
  return { label: R.STOPS_SHORT_LABEL, title: `${says(render.stops_short)} ${R.STOPS_SHORT_KEPT}` };
}

/** Adds the mark after a name cell `fillNameCell` filled. */
export function appendStopsShortMark(cell, job) {
  appendMark(cell, stopsShortMark(job), 'rj-stops-short');
}
