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

/** Whether a queued demo (or an analysis report's demo_info) is damaged
 *  partway (#811): it reads up to a break. */
export function isDamagedDemo(demo) {
  return demo?.damage != null;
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
 * (`cut_at_hole`, #1983) says so; a gap ahead of such a cut reads as a gap.
 * `size(bytes)` words the bytes left unread.
 */
export function breaksAtCell(hole, size) {
  const R = STRINGS.REPAIR;
  const clock = clockFloor(hole?.after_secs || 0);
  const rest = size(hole?.bytes_unread || 0);
  return hole?.cut_at_hole
    ? { text: R.cutOffAt(clock, rest), title: R.cutOffTitle(clock) }
    : { text: R.breaksAt(clock, rest), title: R.BREAKS_TITLE };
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
      const kept = result.percent_kept.toFixed(1);
      const name = fileNameOf(result.written || '');
      if (result.stall_updates > 0 && result.holes.length === 0 && !result.ends_at_last_hole) return R.stallRepaired(name);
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

/** The tooltip listing a repair's gaps, or '' when it found none. */
export function repairGapsTitle(result) {
  const list = gapsText(result?.holes);
  return list ? STRINGS.REPAIR.gapsTitle(list) : '';
}
