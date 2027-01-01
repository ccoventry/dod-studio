// queue_repair_hint.js
// A Master Demo Queue row's buttons for a demo damaged partway (#15): "Damaged
// · Repair", and for one that recorded more than one map as well, "Repair &
// Split" (its Split button is greyed out by queue_multimap.js: the damage
// stops a split). The maps are the row's own or, when the damage hides the
// level change, those the repair check's scan finds past it
// (repair_status.js). Once the repair's maps were split next to it
// (split_status.js counts the repair's pieces), the row needs neither and
// shows none, and neither does a demo whose damage the repair has no break
// to cut out (repair_status.js). When a repair was already saved next to it
// (repaired_copy.js), as a Cancel Scan during a repair leaves it (#1735),
// "Add its repair" puts that file in the row's place. A demo whose own scan
// lists one map, but whose repair was split by the maps found past the
// damage (Repair & Split), gets no "Already split" note from
// queue_multimap.js; when Cancel Scan kept it, its hint shows "Add its maps"
// alone, which puts those pieces in its place as a split job. A demo that is
// only stalled (#2297) has "Add its repair" alone, and only while a repair
// of it is saved next to it (stalledRepairHint). The jobs
// themselves are queue_repair.js's and queue_split.js's, through the
// handlers main.js passes in. A repair job and a split job of one demo never
// run at once.

import { isDamagedDemo, isStalledDemo, repairProgressBar } from './repair_view.js';
import { isAlreadySplit, splitStatus } from './split_status.js';
import { offersRepair, repairMaps, repairableStatus } from './repair_status.js';
import { repairedCopyStatus } from './repaired_copy.js';
import { JOB, isMultiMapDemo, isSplitting, jobOutcome, refreshSplitHints, startSplit } from './queue_multimap.js';
import { clockFloor } from './time_format.js';
import { pathKey, fileNameOf } from './path_display.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;

/**
 * The row's repair buttons in one span, or null for a whole demo (or when no
 * handler is wired). `handlers.repair(demo, update)` and, for a multi-map
 * demo (its own maps or `repairable`'s), `handlers.repairSplit(demo, update)` run on click without selecting
 * the row; the first `update(p)` (a RepairProgress, or a `{ pct, text }`
 * view) swaps the buttons for a progress bar until the job ends. The span
 * hides once `repairable` (repair_status.js) finds nothing for the repair
 * to cut out, or `status` finds the repair's maps already split. When
 * `copy` (repaired_copy.js) finds a repair already saved next to the demo
 * and `handlers.addRepair(demo, copyPath, update)` is wired, an "Add its
 * repair" button runs it as the path's job, like Repair. When the repair's
 * maps are split for a demo whose own maps are one (queue_multimap.js shows
 * no hint for it) and `handlers.addPieces(demo, files)` is wired, the span
 * stays with an "Add its maps" button alone, run as the path's split job
 * (queue_multimap.js startSplit).
 * `repairLabel` words the Repair button where the row's "Damaged · " would
 * repeat the line around it (Highlight Details' warning, #1668). `onOffer(offer,
 * tried, missingEnd)` hears what the hint offers each time that changes: 'checking'
 * (the repair check has not answered: the button shows, but nothing is said
 * of what Repair can do, #1974), 'offered', 'cannot' (no gap to cut out),
 * 'split' (already repaired and split) or 'running' (a job for this demo
 * started or was joined), so the text around it can stop saying "Repair"
 * when there is nothing to press, and 'cut_off' in place of 'offered' for a
 * file cut off before its end, which plays up to the cut while the console's
 * playdemo refuses it until it is repaired (#1983). `tried` is what the last
 * repair of the demo came to (repair_status.js's `lastTry`), or null,
 * and `missingEnd` whether a fuller copy of the demo can bring back the end
 * its file lacks, which a repair can't.
 *
 * One job runs per demo path (`jobs` below): every hint built for that path,
 * the row's and Highlight Details', shows its bar, and a redraw during the job
 * builds a hint that joins it. A second start is refused.
 */
export function damagedRepairHint(demo, handlers, { status = splitStatus, repairable = repairableStatus, copy = repairedCopyStatus, repairLabel = R.QUEUE_BUTTON, onOffer = () => {} } = {}) {
  if (!isDamagedDemo(demo) || !handlers?.repair) return null;
  const hint = document.createElement('span');
  hint.className = 'multimap-hint damaged-repair-hint';
  const clock = clockFloor(demo.damage.read_up_to_secs);
  const repairBtn = jobButton(repairLabel, R.queueButtonTitle(clock), demo, hint, { run: handlers.repair, kind: 'repair' });
  hint.append(repairBtn);
  const own = demo.signon_maps || [];
  let maps = repairMaps(own, repairable.lastMaps(demo.path));
  let both = false;
  // Repaired and split already, or nothing to repair: nothing to offer.
  let split = maps.length > 1 ? status.last(demo.path) : null;
  let canRepair = repairable.last(demo.path);
  let saved = handlers.addRepair ? copy.last(demo.path) : null;
  const addBtn = handlers.addRepair
    ? jobButton(R.QUEUE_ADD_REPAIR_BUTTON, '', demo, hint, { run: (d, update) => handlers.addRepair(d, saved, update), kind: 'repair' })
    : null;
  if (addBtn) {
    addBtn.hidden = !saved;
    hint.append(addBtn);
  }
  // Add its maps for a one-map row whose repair's maps are split: a row
  // with two maps of its own has it beside queue_multimap.js's note.
  let pieces = [];
  const piecesBtn = handlers.addPieces && !isMultiMapDemo(demo) ? addPiecesButton(demo, hint, () => pieces, handlers.addPieces) : null;
  if (piecesBtn) hint.append(piecesBtn);
  let splitBtn = null;
  // An answer already kept counts as answered; else the check below answers,
  // with null when it fails (then Repair is offered, as before the answer).
  let answered = canRepair !== null;
  // Repair & Split once there is a second map: the row's own, or the
  // repair check's scan past the damage (repair_status.js).
  const splits = () => Boolean(handlers.repairSplit) && maps.length > 1;
  const show = () => {
    if (hint.dataset.running) return;
    if (!both && splits()) {
      both = true;
      splitBtn = jobButton(R.REPAIR_SPLIT_BUTTON, R.REPAIR_SPLIT_TITLE, demo, hint, { run: handlers.repairSplit, kind: 'repairSplit' });
      repairBtn.after(splitBtn);
    }
    const done = isAlreadySplit(split);
    pieces = done && piecesBtn ? split.files || [] : [];
    const addPieces = pieces.length > 0;
    repairBtn.hidden = addPieces;
    if (splitBtn) splitBtn.hidden = addPieces;
    if (addBtn) {
      addBtn.hidden = !saved || addPieces;
      addBtn.title = saved ? R.queueAddRepairTitle(fileNameOf(saved)) : '';
    }
    if (piecesBtn) {
      piecesBtn.hidden = !addPieces;
      piecesBtn.title = addPieces ? STRINGS.WORKSPACE.multiMapAddPiecesTitle(pieces) : '';
    }
    const offered = offersRepair(demo, canRepair);
    // A file cut off before its end has lost its directory: it plays up to
    // the cut, but the console's playdemo refuses it until repaired (#1983).
    const cutOff = offered && repairable.lastCutOff?.(demo.path) === true;
    const missingEnd = repairable.lastMissingEnd?.(demo.path) === true;
    repairBtn.title = cutOff ? R.queueButtonTitleCutOff(clock, missingEnd) : R.queueButtonTitle(clock, missingEnd);
    hint.hidden = addPieces ? false : done || !offered;
    const offer = done ? 'split' : !answered ? 'checking' : cutOff ? 'cut_off' : offered ? 'offered' : 'cannot';
    onOffer(offer, repairable.lastTry?.(demo.path) ?? null, missingEnd);
  };
  // Whether the repair's maps are split next to it, asked with the list the
  // repair is split by, as queue_multimap.js does. A hint built while the
  // demo's job runs asks too, though it shows no button yet.
  const checkSplit = () => {
    if (splits()) status.check(demo.path, maps).then((answer) => { split = answer; show(); });
  };
  // A job's end can change the answers (a repair that found nothing to cut
  // out, or one whose repair or maps are saved now but not in the queue).
  const checkCopy = () => {
    if (addBtn) copy.check(demo.path).then((answer) => { saved = answer; show(); });
  };
  hint.refresh = () => { canRepair = repairable.last(demo.path); show(); checkCopy(); checkSplit(); };
  hint.announce = onOffer;
  joinJob(demo.path, hint);
  show();
  checkCopy();
  repairable.checkMaps(demo.path, own).then((scanned) => {
    answered = true;
    canRepair = repairable.last(demo.path);
    maps = repairMaps(own, scanned);
    show();
    checkSplit();
  });
  return hint;
}

/**
 * The row's "Add its repair" button alone, for a demo with a connection stall
 * (#2297), or null for any other (damagedRepairHint has a damaged demo's).
 * Such a demo plays in Studio, so its row offers no Repair; but when Cancel
 * Scan stopped the scan of the copy Repair first wrote, that copy is next to
 * it (`copy`, repaired_copy.js) and this button puts it in the row's place
 * (#1735). The span hides while there is none. It runs as the path's one job,
 * like the damaged demo's.
 */
export function stalledRepairHint(demo, handlers, { copy = repairedCopyStatus } = {}) {
  if (!isStalledDemo(demo) || !handlers?.addRepair) return null;
  const hint = document.createElement('span');
  hint.className = 'multimap-hint damaged-repair-hint';
  let saved = copy.last(demo.path);
  const btn = jobButton(R.QUEUE_ADD_REPAIR_BUTTON, '', demo, hint, { run: (d, update) => handlers.addRepair(d, saved, update), kind: 'repair' });
  hint.append(btn);
  const show = () => {
    hint.hidden = !saved;
    btn.title = saved ? R.queueAddRepairTitle(fileNameOf(saved)) : '';
  };
  hint.refresh = () => {
    show();
    copy.check(demo.path).then((answer) => { saved = answer; show(); });
  };
  joinJob(demo.path, hint);
  hint.refresh();
  return hint;
}

/** The job running for each demo path (pathKey): `{ hints, last, promise,
 *  kind }`, the hints showing it, the newest progress `update` got
 *  (undefined before the first; null is the repair's own first report), what
 *  it resolves to and what it runs ('repair' or 'repairSplit'). */
const jobs = new Map();
/** The last job that ended for each path, `{ seq, kind, result }` (result
 *  null when it threw), numbered by `ended`: Repair first (#1983) asks for a
 *  job that ended after its ask opened (repairEndedSince). */
const lastEnded = new Map();
let ended = 0;
/** Every hint built for a path (weakly held, so a hint nothing shows any more
 *  is collected), so a job started from one reaches the others. */
const hintsByPath = new Map();

/** The path's hints still alive; drops the collected ones and an empty entry. */
function liveHints(key) {
  const refs = hintsByPath.get(key);
  if (!refs) return [];
  const alive = [];
  refs.forEach((ref) => {
    const h = ref.deref();
    if (h) alive.push(h);
    else refs.delete(ref);
  });
  if (refs.size === 0) hintsByPath.delete(key);
  return alive;
}

/** Registers `hint` for `path`, and joins the job already running for it. */
function joinJob(path, hint) {
  const key = pathKey(path);
  liveHints(key);
  const refs = hintsByPath.get(key) || new Set();
  refs.add(new WeakRef(hint));
  hintsByPath.set(key, refs);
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
  hint.announce?.('running');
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

/** The repair hint's "Add its maps": runs `addPieces(demo, files())` as the
 *  path's split job (queue_multimap.js startSplit, which refuses a second),
 *  without selecting the row; refused while a repair job runs for it. `hint`
 *  asks again once it ends: a row kept because a piece was gone offers Repair. */
function addPiecesButton(demo, hint, files, addPieces) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'damaged-repair-btn damaged-add-pieces-btn';
  btn.textContent = STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES;
  btn.hidden = true;
  btn.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    const list = files();
    if (list.length === 0 || isRepairing(demo.path) || isSplitting(demo.path)) return;
    btn.disabled = true;
    startSplit(demo, (d) => addPieces(d, list)).finally(() => {
      btn.disabled = false;
      hint.refresh();
    });
  });
  return btn;
}

/** One of the hint's buttons: runs `run(demo, update)`, a job of `kind`,
 *  for the demo's path (refused while another job runs for it), with every
 *  hint of that path showing one bar while it runs. */
function jobButton(label, title, demo, hint, { run, kind }) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'damaged-repair-btn';
  btn.textContent = label;
  btn.title = title;
  btn.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    // A second start is refused: the click does nothing while a job runs.
    if (isRepairing(demo.path)) return;
    runRepairJob(demo, run, hint, kind).catch(() => {
      // runRepairJob has logged the failure (queueFailed) and reset the bars.
    });
  });
  return btn;
}

/**
 * Runs `run(demo, update)` as the one job for the demo's path, `kind`
 * 'repair' or 'repairSplit' (repairJobFor tells them apart): every hint
 * built for that path (and `hint`, when given) shows one bar and offers no
 * button until it ends. Called while a job already runs for the path, it
 * starts nothing and returns that job's promise, so Repair first (#1983) and
 * a row's Repair never repair one file twice. While a split job runs for
 * the path (Add its maps, queue_multimap.js isSplitting) it starts nothing,
 * logs why and resolves false (not repaired): that job's scan swaps the
 * same row out, and a repair's would swap it a second time. Resolves to
 * what `run` resolves to; rejects with what it threw, after logging it.
 */
export function runRepairJob(demo, run, hint = null, kind = 'repair') {
  const key = pathKey(demo.path);
  const running = jobs.get(key);
  if (running) return running.promise;
  if (isSplitting(demo.path)) {
    logFrontendEvent(R.queueRepairBusySplitLog(fileNameOf(demo.path)));
    return Promise.resolve(false);
  }
  // The promise is there before `run` starts: what its first step sets off may
  // ask for the job (repairJobFor) and wait on it.
  let follow;
  const promise = new Promise((resolve) => { follow = resolve; });
  const job = { hints: new Set(), last: undefined, promise, kind };
  jobs.set(key, job);
  lastEnded.delete(key);
  // The clicked hint is always in its own job, whatever the path's other
  // hints are; the rest of the path's live hints join it.
  for (const h of new Set([hint, ...liveHints(key)].filter(Boolean))) {
    job.hints.add(h);
    beginRunning(h);
  }
  const update = (p) => {
    job.last = p;
    job.hints.forEach((h) => showProgress(h, p));
  };
  follow((async () => {
    let result = null;
    try {
      result = await run(demo, update);
      return result;
    } catch (err) {
      // The repair reports its own failures; this is a scan or a carry that threw after it.
      logFrontendEvent(R.queueFailed(fileNameOf(demo.path), err));
      throw err;
    } finally {
      lastEnded.set(key, { seq: ++ended, kind, result });
      jobs.delete(key);
      job.hints.forEach(endRunning);
      liveHints(key);
      refreshSplitHints(demo.path);
    }
  })());
  return promise;
}

/** The repair job running for `path`, `{ promise, kind }` (runRepairJob), or
 *  null: Repair first (#1983) waits on one the row started rather than
 *  starting its own, and needs to know whether it repairs or repairs and
 *  splits. */
export function repairJobFor(path) {
  const job = jobs.get(pathKey(path));
  return job ? { promise: job.promise, kind: job.kind } : null;
}

/** How many repair jobs have ended so far: what repairEndedSince counts from. */
export function repairJobsEnded() {
  return ended;
}

/** The repair job for `path` that ended after `seq` (repairJobsEnded),
 *  `{ kind, result }`, or null: a Repair all that repaired a demo between
 *  Repair first's ask and its answer has swapped the demo's row for its copy,
 *  so Repair first takes that result rather than repairing it again (#2046). */
export function repairEndedSince(path, seq) {
  const last = lastEnded.get(pathKey(path));
  return last && last.seq > seq ? { kind: last.kind, result: last.result } : null;
}

/** Whether a repair of the demo at `path` is running. */
export function isRepairing(path) {
  return jobs.has(pathKey(path));
}

/** Repairs `demo` with `run(demo, update)` as its one job (Repair all runs it
 *  for each demo); resolves a JOB outcome. */
export async function startRepair(demo, run) {
  // Repair all (#2065) gets a JOB outcome: BUSY when a job already runs for
  // the path (it starts nothing) or the handler answered that a repair started
  // elsewhere does (ALREADY_REPAIRING), FAILED for a handler answering false or
  // throwing (runRepairJob has logged the throw). BUSY too while a split
  // job (Add its maps) runs for it.
  if (isRepairing(demo.path) || isSplitting(demo.path)) return JOB.BUSY;
  try {
    return jobOutcome(await runRepairJob(demo, run));
  } catch {
    return JOB.FAILED;
  }
}
