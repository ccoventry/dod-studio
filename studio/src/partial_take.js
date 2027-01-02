// partial_take.js
// The Render tab's mark on a partial take (#2110): an OBS take that started
// late (#1109), was cut by the batch's end (#2115) or by its demo's end, had
// its stop fail (#2066), or that Studio never saw stop; or an HLAE take whose
// sound file was never finished.
// The scan reads why from the files beside the take (`partial` on each
// row); the row says it beside the take's name, and take cleanup leaves the
// take alone, so the tooltip says that too.
import { STRINGS } from './strings.js';

/** The mark for a row's `partial`, `{ label, title }`, or `null` for a whole
 *  take. */
export function partialTakeMark(partial) {
  if (!partial) return null;
  const R = STRINGS.RENDER;
  let why;
  switch (partial.why) {
    // In ms, as the activity log and Last Batch say it: a late start can be
    // a few tens of ms, which seconds round to nothing.
    case 'started_late': why = R.partialTakeStartedLate(Math.round(Number(partial.ms) || 0)); break;
    case 'cut_by_batch_end': why = R.PARTIAL_TAKE_CUT_BY_BATCH_END; break;
    case 'cut_by_demo_end': why = R.PARTIAL_TAKE_CUT_BY_DEMO_END; break;
    case 'salvaged': why = R.PARTIAL_TAKE_SALVAGED; break;
    case 'not_stopped': why = R.PARTIAL_TAKE_NOT_STOPPED; break;
    case 'unreadable': why = R.PARTIAL_TAKE_UNREADABLE; break;
    case 'sound_unfinished': why = R.PARTIAL_TAKE_SOUND_UNFINISHED; break;
    // A reason a newer build added: still partial, still kept.
    default: why = R.PARTIAL_TAKE_OTHER;
  }
  return { label: R.PARTIAL_TAKE_LABEL, title: `${why} ${R.PARTIAL_TAKE_KEPT}` };
}

/** Fills a row's name cell: the name, and the mark when the take is partial. */
export function fillNameCell(cell, job) {
  if (!cell) return;
  cell.textContent = job.name;
  appendMark(cell, partialTakeMark(job.partial), 'rj-partial');
}

/** Adds a row's `mark` (`{ label, title }`, `null` for none) after its name. */
export function appendMark(cell, mark, className) {
  if (!cell || !mark) return;
  const chip = document.createElement('span');
  chip.className = className;
  chip.textContent = mark.label;
  chip.title = mark.title;
  cell.append(' ', chip);
}
