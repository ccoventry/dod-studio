// repair_view.js
// How a damaged demo's repair (#15) shows: its progress as a bar and a step
// line, and what it came to in a sentence. Shared by the Demo Auditor's
// Damaged Demos tab, the Master Queue's Repair button and the Demo
// Analyzer's Repair now. The repair itself is demo_repair_manager.rs, which
// sends `repair_progress` events ({ path, progress: { step, fraction } }) and
// resolves a RepairResult ({ verdict, written, holes, seconds_lost,
// percent_kept, ends_at_last_hole, stall_updates, reasons }).
//
// Pure, apart from the bar's own elements.

import { STRINGS } from './strings.js';
import { clockFloor } from './time_format.js';
import { fileNameOf } from './path_display.js';
import { isAlreadyRepairing } from './repair_error.js';

/** How the analysis's reason for a cut-off demo starts (analysis's
 *  demo_info.rs, CUT_OFF_REASON). */
const CUT_OFF_REASON = 'the file was cut off before its end';

/** Whether `damage`'s reason, as this or an earlier build saved it, is that
 *  the file was cut off before its end (#1983). */
export function isCutOffReason(damage) {
  return damage?.reason?.startsWith(CUT_OFF_REASON) === true;
}

/** Whether the file a queued demo was scanned from had lost its directory:
 *  cut off before its end, with or without a gap ahead of the cut. A file
 *  with the same key (size and first 64 KB) that has one is then a fuller
 *  copy, not the same file: an interrupted copy can have its full size
 *  (#2059). */
export function scannedCutOff(demo) {
  return demo?.lost_directory === true || isCutOffReason(demo?.damage);
}

/** Whether an older build scanned a demo without noting its directory, where
 *  that matters: a damaged one, or one read as holding nothing, as a build
 *  before #2059 read a copy that stopped partway at its full size. */
export function directoryUnknown(demo) {
  return demo?.lost_directory === undefined && (demo?.damage != null || demo?.playback_frames === 0);
}

/** Whether a queued demo (or an analysis report's demo_info) is damaged
 *  partway (#811): it reads up to a break. */
export function isDamagedDemo(demo) {
  return demo?.damage != null;
}

/** Whether a queued demo's connection stall stops it outside DoD Studio
 *  (#2297) and nothing else is wrong with it: Repair first puts it right. */
export function isStalledDemo(demo) {
  return Number.isFinite(demo?.stall_stop_secs) && !isDamagedDemo(demo);
}

/** `{ pct, text }` for one RepairProgress: pct 0-100, whole numbers. */
export function repairProgressView(p) {
  const pct = Math.max(0, Math.min(100, Math.round((p?.fraction || 0) * 100)));
  const step = STRINGS.REPAIR.STEP[p?.step] || STRINGS.REPAIR.STEP.finding_holes;
  return { pct, text: STRINGS.REPAIR.progressLine(step, pct) };
}

/**
 * A progress bar for a repair: `{ el, update(p) }`, `update` taking a
 * RepairProgress or a `{ pct, text }` view. Starts at 0% on the first step,
 * so it shows something the moment the button is pressed.
 */
export function repairProgressBar() {
  const el = document.createElement('div');
  el.className = 'split-progress repair-progress';
  el.innerHTML = '<div class="progress-bar-container"><div class="progress-bar-fill" style="width: 0%"></div></div>'
    + '<span class="split-progress-text"></span>';
  const fill = el.querySelector('.progress-bar-fill');
  const text = el.querySelector('.split-progress-text');
  const update = (p) => {
    const view = p && 'pct' in p ? p : repairProgressView(p);
    fill.style.width = `${view.pct}%`;
    text.textContent = view.text;
  };
  update(null);
  return { el, update };
}

/**
 * The Damaged Demos tab's "Breaks at" cell for a demo's first hole: `{ text,
 * title }`. A first hole where the file was cut off before its end
 * (`cut_at_hole`, #1983) says so; a gap ahead of such a cut reads as a gap,
 * and a recording that lost only its directory (`all_there`) as no gap.
 * `size(bytes)` words the bytes left unread.
 */
export function breaksAtCell(hole, size) {
  const R = STRINGS.REPAIR;
  const clock = clockFloor(hole?.after_secs || 0);
  if (hole?.all_there) return { text: R.NO_GAP, title: R.NO_GAP_TITLE };
  const rest = size(hole?.bytes_unread || 0);
  return hole?.cut_at_hole
    ? { text: R.cutOffAt(clock, rest), title: R.cutOffTitle(clock, hole.missing_end) }
    : { text: R.breaksAt(clock, rest), title: R.breaksTitle(hole?.missing_end) };
}

/** The gaps as "0:39–1:08 (29 s), 13:36–13:48 (13 s)". */
export function gapsText(holes) {
  return (holes || [])
    .map((h) => STRINGS.REPAIR.gap(clockFloor(h.before_secs), clockFloor(h.after_secs), Math.round(h.lost_secs)))
    .join(', ');
}

/** One sentence for what a repair came to. */
export function repairResultText(result) {
  const R = STRINGS.REPAIR;
  switch (result?.verdict) {
    case 'repaired': {
      // Rounded down, so only a repair that kept all of it says 100.
      const kept = (Math.floor(result.percent_kept * 10) / 10).toFixed(1);
      const name = fileNameOf(result.written || '');
      if (result.stall_updates > 0 && result.holes.length === 0 && !result.ends_at_last_hole) return R.stallRepaired(name);
      if (result.holes.length === 0 && !result.ends_at_last_hole) return R.repairedDirectory(name);
      // The break after which nothing could be read is not one of `holes`
      // (each of those has recording on both sides): damage that runs to
      // the end of the file has no gap at all.
      if (result.ends_at_last_hole && result.holes.length === 0) return R.repairedEndCutOff(kept, name);
      const text = R.repaired(result.holes.length, Math.round(result.seconds_lost), kept, name);
      return result.ends_at_last_hole ? `${text} ${R.ENDS_AT_LAST_GAP}` : text;
    }
    case 'not_damaged': return R.NOT_DAMAGED;
    case 'refused': return R.refused(result.reasons || []);
    case 'cancelled': return R.CANCELLED;
    default: return '';
  }
}

/** What the repair in a Repair & Split did, for the brackets of its one line
 *  (repair_split.js), told apart as repairResultText tells them: the gaps cut
 *  out and whether it ends at a break after them, or for a repair with none
 *  that it ends at the break or put a connection stall right; '' for neither. */
export function repairSplitDidText(result) {
  const R = STRINGS.REPAIR;
  const gaps = result.holes.length;
  if (gaps > 0) return result.ends_at_last_hole ? R.repairSplitGapsEndsAtBreak(gaps) : R.repairSplitGaps(gaps);
  if (result.ends_at_last_hole) return R.REPAIR_SPLIT_ENDS_AT_BREAK;
  return result.stall_updates > 0 ? R.REPAIR_SPLIT_STALL : '';
}

/** The line, where the demo is on show, for a repair that threw `err`:
 *  `failed(err)`, or that one of it was already running. */
export function repairFailedText(err, failed = STRINGS.REPAIR.failed) {
  return isAlreadyRepairing(err) ? STRINGS.REPAIR.ALREADY_RUNNING : failed(err);
}

/** The same for the demo called `name`, as a toast and the queue's line say
 *  it: `{ text, type }`, the toast's type with it. */
export function repairFailedToast(name, err) {
  const R = STRINGS.REPAIR;
  return isAlreadyRepairing(err)
    ? { text: R.alreadyRunningFor(name), type: 'info' }
    : { text: R.queueFailed(name, err), type: 'error' };
}

/** The tooltip listing a repair's gaps, or '' when it found none. */
export function repairGapsTitle(result) {
  const list = gapsText(result?.holes);
  return list ? STRINGS.REPAIR.gapsTitle(list) : '';
}
