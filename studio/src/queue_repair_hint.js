// queue_repair_hint.js
// A Master Demo Queue row's buttons for a demo damaged partway (#15): "Damaged
// · Repair", and for one that recorded more than one map as well, "Repair &
// Split" (its Split button is greyed out by queue_multimap.js: the damage
// stops a split). The maps are the row's own or, when the damage hides the
// level change, those the repair check's scan finds past it
// (repair_status.js). Once the repair's maps were split next to it
// (split_status.js counts the repair's pieces), the row needs neither and
// shows none, and neither does a demo whose damage the repair has no break
// to cut out (repair_status.js). The jobs themselves are queue_repair.js's,
// through the handlers main.js passes in.

import { isDamagedDemo, repairProgressBar } from './repair_view.js';
import { isAlreadySplit, splitStatus } from './split_status.js';
import { offersRepair, repairMaps, repairableStatus } from './repair_status.js';
import { clockFloor } from './time_format.js';
import { pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;

/**
 * The row's repair buttons in one span, or null for a whole demo (or when no
 * handler is wired). `handlers.repair(demo, update)` and, for a multi-map
 * demo (its own maps or `repairable`'s), `handlers.repairSplit(demo, update)` run on click without selecting
 * the row; the first `update(p)` (a RepairProgress, or a `{ pct, text }`
 * view) swaps the buttons for a progress bar until the job ends. The span
 * hides once `repairable` (repair_status.js) finds nothing for the repair
 * to cut out, or `status` finds the repair's maps already split.
 * `repairLabel` words the Repair button where the row's "Damaged · " would
 * repeat the line around it (Highlight Details' warning, #1668). `onOffer(offer)`
 * hears what the hint offers each time that changes: 'offered', 'cannot' (no
 * gap to cut out) or 'split' (already repaired and split), so the text around
 * it can stop saying "Repair" when there is nothing to press.
 *
 * One job runs per demo path (`jobs` below): every hint built for that path,
 * the row's and Highlight Details', shows its bar, and a redraw during the job
 * builds a hint that joins it. A second start is refused.
 */
export function damagedRepairHint(demo, handlers, { status = splitStatus, repairable = repairableStatus, repairLabel = R.QUEUE_BUTTON, onOffer = () => {} } = {}) {
  if (!isDamagedDemo(demo) || !handlers?.repair) return null;
  const hint = document.createElement('span');
  hint.className = 'multimap-hint damaged-repair-hint';
  hint.append(jobButton(repairLabel, R.queueButtonTitle(clockFloor(demo.damage.read_up_to_secs)), demo, handlers.repair, hint));
  const own = demo.signon_maps || [];
  let maps = repairMaps(own, repairable.lastMaps(demo.path));
  let both = false;
  // Repaired and split already, or nothing to repair: nothing to offer.
  let split = maps.length > 1 ? status.last(demo.path) : null;
  let canRepair = repairable.last(demo.path);
  const show = () => {
    if (hint.dataset.running) return;
    // Repair & Split once there is a second map: the row's own, or the
    // repair check's scan past the damage (repair_status.js).
    if (!both && handlers.repairSplit && maps.length > 1) {
      both = true;
      hint.append(jobButton(R.REPAIR_SPLIT_BUTTON, R.REPAIR_SPLIT_TITLE, demo, handlers.repairSplit, hint));
    }
    const done = isAlreadySplit(split);
    const offered = offersRepair(demo, canRepair);
    hint.hidden = done || !offered;
    onOffer(done ? 'split' : offered ? 'offered' : 'cannot');
  };
  // A job's end can change the answer (a repair that found nothing to cut out).
  hint.refresh = () => { canRepair = repairable.last(demo.path); show(); };
  joinJob(demo.path, hint);
  show();
  repairable.checkMaps(demo.path, own).then((scanned) => {
    canRepair = repairable.last(demo.path);
    maps = repairMaps(own, scanned);
    show();
    // Asked with the list the repair is split by, as queue_multimap.js does.
    if (both) status.check(demo.path, maps).then((answer) => { split = answer; show(); });
  });
  return hint;
}

/** The job running for each demo path (pathKey): `{ hints, last }`, the hints
 *  showing it and the newest progress `update` got (null before the first). */
const jobs = new Map();
/** Every hint built for a path, so a job started from one reaches the others. */
const hintsByPath = new Map();

/** Registers `hint` for `path`, and joins the job already running for it. */
function joinJob(path, hint) {
  const key = pathKey(path);
  const all = hintsByPath.get(key) || new Set();
  if (all.size > 8) all.forEach((h) => { if (!h.isConnected) all.delete(h); });
  all.add(hint);
  hintsByPath.set(key, all);
  const job = jobs.get(key);
  if (!job) return;
  job.hints.add(hint);
  beginRunning(hint);
  if (job.last !== undefined) showProgress(hint, job.last);
}

/** The hint's buttons give way: disabled at once, hidden behind a bar when
 *  the first progress arrives. */
function beginRunning(hint) {
  hint.querySelectorAll('button').forEach((b) => { b.disabled = true; });
  hint.dataset.running = '1';
}

function showProgress(hint, p) {
  let bar = hint.progressBar;
  if (!bar) {
    bar = repairProgressBar();
    bar.el.classList.add('multimap-split-progress');
    hint.append(bar.el);
    hint.progressBar = bar;
    hint.querySelectorAll('button').forEach((b) => { b.hidden = true; });
  }
  bar.update(p);
}

function endRunning(hint) {
  hint.progressBar?.el.remove();
  hint.progressBar = null;
  hint.querySelectorAll('button').forEach((b) => { b.hidden = false; b.disabled = false; });
  delete hint.dataset.running;
  hint.refresh?.();
}

/** One of the hint's buttons: runs `run(demo, update)` for the demo's path
 *  (refused while another job runs for it), with every hint of that path
 *  showing one bar while it runs. */
function jobButton(label, title, demo, run, hint) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'damaged-repair-btn';
  btn.textContent = label;
  btn.title = title;
  btn.addEventListener('click', async (e) => {
    e.stopPropagation(); // do not select the row
    const key = pathKey(demo.path);
    if (jobs.has(key)) return;
    const job = { hints: new Set(), last: undefined };
    jobs.set(key, job);
    for (const h of hintsByPath.get(key) || [hint]) {
      if (h === hint || h.isConnected) { job.hints.add(h); beginRunning(h); }
    }
    const update = (p) => {
      job.last = p;
      job.hints.forEach((h) => showProgress(h, p));
    };
    try {
      await run(demo, update);
    } finally {
      jobs.delete(key);
      job.hints.forEach(endRunning);
    }
  });
  return btn;
}
