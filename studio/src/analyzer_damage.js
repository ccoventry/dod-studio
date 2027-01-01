// analyzer_damage.js
// A demo damaged partway (#811): the analyzer reads it up to the first frame
// that does not parse, and everything the Demo Analyzer shows stops there.
// It says so above every tab, with where it stopped on the viewdemo clock,
// and offers Repair now (#15): the repair is the caller's, through `onRepair`.
// Damage the repair has no break to cut out (repair_status.js) keeps the
// notice, which says Repair can't fix it instead of offering it. Once the
// repair's maps were split next to the demo (split_status.js, asked with the
// maps repair_status.js found past the damage, as the queue row asks), the
// notice offers neither button: the work is done, and another Repair would
// only write a second copy.
//
// Pure, apart from the banner it fills in.

import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';
import { clockFloor } from './time_format.js';
import { escapeHtml as esc } from './html.js';
import { isCutOffReason, repairFailedText, repairProgressBar } from './repair_view.js';
import { isUnrepairableDamage, repairMaps, repairableStatus } from './repair_status.js';
import { isAlreadySplit, splitStatus } from './split_status.js';

/** A byte count as "14.2 MB" or "312 KB" (byte_size.js). */
export const sizeText = mbOrKbText;

/** The notice for a damaged demo's report, or null for one that read to the
 *  end (and for an older cache entry, which has no `damage`). A file cut off
 *  before its end (#1983: `cutOff`, the repair check's answer, or the
 *  analysis's own reason, whose longer words an earlier build may have saved)
 *  gets its own notice. `missingEnd`: the check found that a fuller copy can
 *  bring back the end the file lacks, which either notice then says. */
export function damageNotice(report, { cutOff = false, missingEnd = false } = {}) {
  const damage = report?.demo_info?.damage;
  if (!damage) return null;
  const clock = clockFloor(damage.read_up_to_secs || 0);
  const end = missingEnd ? STRINGS.REPAIR.MISSING_END : '';
  if (cutOff || damage.bytes_unread === 0 || isCutOffReason(damage)) return STRINGS.ANALYZER.cutOffDemoNotice(clock) + end;
  return STRINGS.ANALYZER.damagedDemoNotice(
    clock,
    sizeText(damage.bytes_unread),
    damage.reason || STRINGS.ANALYZER.DAMAGED_DEMO_REASON_UNKNOWN,
  ) + end;
}

/**
 * Fills `el` with the notice for `report`, or hides it. With `onRepair`, the
 * notice has a Repair now button that runs `onRepair(update)`, with
 * `update(p)` for the banner's bar (a RepairProgress or a `{ pct, text }`
 * view), and for a demo that recorded more than one map (its report's, or
 * those `repairable`'s scan finds past the damage), a Repair & Split
 * that runs `onRepairSplit(update)` the same way (#15). While one runs both
 * buttons are disabled and the bar shows; if it throws, the banner says why.
 * Each resolves the line the banner shows after. Once `repairable`
 * (repair_status.js) finds no break for the repair to cut out, the notice
 * says Repair can't fix it in place of the buttons, and once `status`
 * (split_status.js) finds the repair's maps already split, the notice shows
 * no buttons either ([alreadySplitNote] says so when nothing else does).
 * With `queueBusy` (the queue repairs or splits the same demo) it says that
 * in the buttons' place: another repair would write a second copy.
 */
export function renderDamageBanner(el, report, onRepair, onRepairSplit, { repairable = repairableStatus, status = splitStatus, queueBusy = false } = {}) {
  if (!el) return;
  const path = report?.file_path || '';
  const known = () => ({
    cutOff: Boolean(path) && repairable.lastCutOff?.(path) === true,
    missingEnd: Boolean(path) && repairable.lastMissingEnd?.(path) === true,
  });
  let notice = damageNotice(report, known());
  el.hidden = !notice;
  el.dataset.path = path;
  // Which draw this is: a check still running for an earlier one, of this demo
  // or another, must not put that one's buttons back.
  const draw = String(Number(el.dataset.draw || 0) + 1);
  el.dataset.draw = draw;
  if (!notice || !onRepair) {
    el.textContent = notice || '';
    return;
  }
  const demo = report.demo_info;
  if (isUnrepairableDamage(demo, repairable.last(path))) {
    renderUnrepairable(el, notice);
    return;
  }
  if (queueBusy) {
    renderNoButtons(el, notice, STRINGS.REPAIR.ANALYZER_QUEUE_BUSY);
    return;
  }
  const own = report?.state?.signon_maps || [];
  const mapsFor = (scanned) => repairMaps(own, scanned);
  const bothFor = (scanned) => Boolean(onRepairSplit) && mapsFor(scanned).length > 1;
  const scannedMaps = path ? repairable.lastMaps(path) : null;
  const both = bothFor(scannedMaps);
  // A split answer already in (this demo was open a moment ago) draws the
  // done state at once, without the buttons flashing up first.
  const lastSplit = both ? status.last(path) : null;
  if (isAlreadySplit(lastSplit)) renderAlreadySplit(el, notice, alreadySplitNote(own, mapsFor(scannedMaps), lastSplit));
  else renderRepairButtons(el, { notice, both, onRepair, onRepairSplit });
  if (!path) return;
  const stillOurs = () => el.dataset.draw === draw && !el.querySelector('button:disabled');
  repairable.checkMaps(path, own).then((scanned) => {
    if (!stillOurs()) return;
    // The check's answer says whether the file was cut off before its end.
    notice = damageNotice(report, known());
    const text = el.querySelector('.analyzer-damage-text');
    if (text) text.textContent = notice;
    if (isUnrepairableDamage(demo, repairable.last(path))) {
      renderUnrepairable(el, notice);
      return;
    }
    const maps = mapsFor(scanned);
    // The scan found maps past the damage: Repair & Split joins Repair now.
    if (!both && bothFor(scanned)) renderRepairButtons(el, { notice, both: true, onRepair, onRepairSplit });
    if (!bothFor(scanned)) return;
    // Asked with the list the repair is split by, as the queue row asks
    // (queue_repair_hint.js), so a repaired-and-split demo reads as split.
    status.check(path, maps).then((answer) => {
      if (stillOurs() && isAlreadySplit(answer)) renderAlreadySplit(el, notice, alreadySplitNote(own, maps, answer));
    });
  });
}

/**
 * The line the damage notice adds once the repair's `maps` were split next
 * to the demo (`answer` split_status.js's), or null when the multi-map notice
 * above it already says so: it shows for a demo whose own analysis (`own`)
 * lists more than one map. Pure.
 */
export function alreadySplitNote(own, maps, answer) {
  if (!isAlreadySplit(answer) || (Array.isArray(own) && own.length > 1)) return null;
  return { text: STRINGS.REPAIR.analyzerAlreadySplit(maps), title: STRINGS.ANALYZER.multiMapAlreadySplitTitle(answer.files || []) };
}

/** The notice for a demo whose repair was already split: no buttons, and
 *  `note` (alreadySplitNote's) when there is one. */
function renderAlreadySplit(el, notice, note) {
  el.innerHTML = `<span class="analyzer-damage-text">${esc(notice)}</span>${note
    ? `<span class="analyzer-damage-already-split" title="${esc(note.title)}">${esc(note.text)}</span>`
    : ''}`;
}

/** The notice for damage the repair has no break to cut out: no buttons. */
function renderUnrepairable(el, notice) {
  renderNoButtons(el, notice, STRINGS.REPAIR.CANNOT_REPAIR);
}

/** The notice with `why`, the reason it has no buttons, in their place. */
function renderNoButtons(el, notice, why) {
  el.innerHTML = `<span class="analyzer-damage-text">${esc(notice)}</span>
    <span class="analyzer-damage-cannot-repair">${esc(why)}</span>`;
}

/** The notice with Repair now (and Repair & Split when `both`). */
function renderRepairButtons(el, { notice, both, onRepair, onRepairSplit }) {
  const R = STRINGS.REPAIR;
  el.innerHTML = `<span class="analyzer-damage-text">${esc(notice)}</span>
    <button type="button" class="analyzer-damage-repair primary-btn" title="${esc(R.ANALYZER_BUTTON_TITLE)}">${esc(R.ANALYZER_BUTTON)}</button>
    ${both ? `<button type="button" class="analyzer-damage-repair-split primary-btn" title="${esc(R.REPAIR_SPLIT_TITLE)}">${esc(R.REPAIR_SPLIT_BUTTON)}</button>` : ''}
    <span class="analyzer-damage-status"></span>`;
  const status = el.querySelector('.analyzer-damage-status');
  const buttons = [...el.querySelectorAll('button')];
  const wire = (btn, run, failed) => btn?.addEventListener('click', async () => {
    buttons.forEach((b) => { b.disabled = true; });
    const bar = repairProgressBar();
    status.replaceChildren(bar.el);
    try {
      const text = await run(bar.update);
      status.textContent = text || '';
    } catch (err) {
      status.textContent = repairFailedText(err, failed);
    } finally {
      buttons.forEach((b) => { b.disabled = false; });
    }
  });
  wire(el.querySelector('.analyzer-damage-repair'), onRepair, R.failed);
  if (both) wire(el.querySelector('.analyzer-damage-repair-split'), onRepairSplit, R.repairSplitFailed);
}
