// queue_multimap.js
// Master Demo Queue demos that recorded more than one map (#217). Such a demo
// works like any other for its first map: its highlights come from that map
// (the analysis stops at the map change) and a capture plays it; the maps
// after it are left out. Its row says so with a "2 maps · Split" button that
// writes each map out as a demo of its own, and once its maps were split next
// to it (split_status.js) a quiet "Already split" note takes the button's
// place. Nothing refuses such a demo. When the demo is still queued with
// its maps split next to it, as a Cancel Scan during a split leaves it
// (#1735), an "Add its maps" button beside that note puts those files in its
// place without splitting again.
//
// The splitting itself (Split Maps' IPC, the queue swap) is main.js's,
// through the callbacks passed in here.

import { splitProgressBar } from './split_progress.js';
import { ALREADY_REPAIRING } from './repair_error.js';
import { isAlreadySplit, splitStatus } from './split_status.js';
import { isDamagedDemo } from './repair_view.js';
import { mapsToSplit, repairableStatus, splitDamageReason } from './repair_status.js';
import { isPicked } from './capture_pick.js';
import { pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

/** Whether a queued demo recorded more than one map. False for a demo from a
 *  project saved before the map list existed (`signon_maps` missing). */
export function isMultiMapDemo(demo) {
  return Array.isArray(demo?.signon_maps) && demo.signon_maps.length > 1;
}

/** The demos with a highlight picked for the next batch that recorded more
 *  than one map. */
export function pickedMultiMapDemos(demos) {
  return (demos || []).filter((d) => isMultiMapDemo(d) && (d.streaks || []).some(isPicked));
}

/**
 * The row's multi-map hint, or null for a one-map demo: the "2 maps · Split"
 * button, or the "Already split" note once `status` (split_status.js's
 * checker) finds the pieces next to the demo. It shows the last answer at
 * once and asks again, so a split made or deleted since shows on the next
 * redraw. Clicking the button runs `onSplit(demo, update)` and doesn't
 * select the row; the first `update(SplitProgress)` swaps the button for a
 * progress bar until it ends. `label` words the button where the row's
 * "2 maps · Split" would repeat the heading around it (#2065).
 * `onAddPieces(demo, files)`, when given, is the "Add its maps" button's,
 * `files` the answer's pieces; it runs as the path's split job, so neither
 * starts while the other runs.
 */
export function multiMapHint(demo, onSplit, { status = splitStatus, repairable = repairableStatus, label = null, onAddPieces = null } = {}) {
  if (!isMultiMapDemo(demo) || !onSplit) return null;
  const hint = document.createElement('span');
  hint.className = 'multimap-hint';
  const btn = splitButton(demo, onSplit, label);
  const note = document.createElement('span');
  note.className = 'multimap-split-note';
  note.textContent = STRINGS.WORKSPACE.MULTI_MAP_ALREADY_SPLIT;
  let files = [];
  const add = onAddPieces ? addPiecesButton(demo, () => files, onAddPieces) : null;
  hint.append(btn, note, ...(add ? [add] : []));
  let last = status.last(demo.path);
  const show = (answer) => {
    last = answer;
    if (btn.dataset.splitting) return; // its bar stays until it ends
    const title = alreadySplitNoteTitle(demo, answer);
    btn.hidden = title !== null;
    note.hidden = title === null;
    if (title !== null) note.title = title;
    files = title !== null ? answer.files || [] : [];
    if (add) {
      add.hidden = files.length === 0;
      add.title = STRINGS.WORKSPACE.multiMapAddPiecesTitle(files);
    }
  };
  const damaged = isDamagedDemo(demo);
  // The repair check answers Repair's offer and the maps its repair is
  // split by, which the "Already split" check then asks with.
  const ask = damaged
    ? () => mapsToSplit(demo.path, demo.signon_maps, true, repairable)
      .then((maps) => {
        holdForRepair(btn, demo, repairable.last(demo.path));
        return status.check(demo.path, maps);
      })
      .then(show)
    : () => status.check(demo.path, demo.signon_maps).then(show);
  // A job's end asks again: a split whose scan was cancelled leaves its
  // pieces next to the demo, and the row then offers Add its maps.
  hint.refresh = () => { show(last); ask(); };
  joinSplit(demo.path, hint);
  show(last);
  if (damaged) holdForRepair(btn, demo, repairable.last(demo.path));
  ask();
  return hint;
}

/** The "Add its maps" button: runs `onAddPieces(demo, files())` as the
 *  path's split job (startSplit), without selecting the row. */
function addPiecesButton(demo, files, onAddPieces) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'multimap-split-btn multimap-add-pieces-btn';
  btn.textContent = STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES;
  btn.hidden = true;
  btn.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    const pieces = files();
    if (pieces.length > 0) startSplit(demo, (d) => onAddPieces(d, pieces));
  });
  return btn;
}

/** The "Already split" note's tooltip for `answer` (split_status.js's, or
 *  null when unknown), naming the files; null while the row should offer
 *  the Split button instead. */
export function alreadySplitNoteTitle(demo, answer) {
  return isAlreadySplit(answer) ? STRINGS.WORKSPACE.multiMapAlreadySplitTitle(demo.signon_maps, answer.files) : null;
}

/** Why the right-click menu's Split Maps can't run for this queue row, from
 *  its hint: the "Already split" note's tooltip (naming the pieces) while
 *  that note shows, a line while the row's split runs, the button's own
 *  reason while a damaged demo waits for its repair (#15), else false. */
export function splitBlockedReason(row) {
  const note = row.querySelector('.multimap-split-note');
  if (note && !note.hidden) return note.title || STRINGS.WORKSPACE.MULTI_MAP_ALREADY_SPLIT;
  const btn = row.querySelector('.multimap-split-btn:not(.multimap-add-pieces-btn)');
  if (!btn?.disabled) return false;
  return btn.dataset.splitting ? STRINGS.WORKSPACE.MULTI_MAP_SPLITTING : btn.title;
}

/** The split running for each demo path (pathKey): `{ hints, last }`, the
 *  hints showing it and the newest progress `update` got (undefined before
 *  the first). One split runs per path (#2065): every hint built for it, the
 *  queue row's and the needs-attention window's, shows its bar and is
 *  disabled, a redraw during the job joins it, and a second start is refused. */
const splitJobs = new Map();
/** Every hint built for a path (weakly held, so a hint nothing shows any
 *  more is collected), so a split started from one reaches the others. */
const hintsByPath = new Map();

function liveHints(key) {
  const refs = hintsByPath.get(key);
  if (!refs) return [];
  const alive = [];
  refs.forEach((ref) => {
    const hint = ref.deref();
    if (hint) alive.push(hint);
    else refs.delete(ref);
  });
  if (refs.size === 0) hintsByPath.delete(key);
  return alive;
}

/** Registers `hint` for `path` and joins the split already running for it. */
function joinSplit(path, hint) {
  const key = pathKey(path);
  liveHints(key);
  const refs = hintsByPath.get(key) || new Set();
  refs.add(new WeakRef(hint));
  hintsByPath.set(key, refs);
  const job = splitJobs.get(key);
  if (!job) return;
  job.hints.add(hint);
  beginSplitting(hint);
  if (job.last !== undefined) showSplitProgress(hint, job.last);
}

function beginSplitting(hint) {
  const btn = hint.querySelector('.multimap-split-btn');
  btn.disabled = true;
  btn.dataset.splitting = '1';
  const add = hint.querySelector('.multimap-add-pieces-btn');
  if (add) add.disabled = true;
}

function showSplitProgress(hint, p) {
  const btn = hint.querySelector('.multimap-split-btn');
  if (!hint.splitBar) {
    hint.splitBar = splitProgressBar();
    hint.splitBar.el.classList.add('multimap-split-progress');
    btn.after(hint.splitBar.el);
    btn.hidden = true;
  }
  hint.splitBar.update(p);
}

function endSplitting(hint) {
  const btn = hint.querySelector('.multimap-split-btn');
  hint.splitBar?.el.remove();
  hint.splitBar = null;
  btn.hidden = false;
  btn.disabled = false;
  delete btn.dataset.splitting;
  const add = hint.querySelector('.multimap-add-pieces-btn');
  if (add) add.disabled = false;
  hint.refresh?.();
}

/** Whether a split of the demo at `path` is running. */
export function isSplitting(path) {
  return splitJobs.has(pathKey(path));
}

/** How a split or repair job ended (`startSplit`, `startRepair`): it did
 *  its work, failed, was cancelled by the user (the handler answered
 *  'cancelled'), or never started because one already runs for the demo. */
export const JOB = { DONE: 'done', FAILED: 'failed', CANCELLED: 'cancelled', BUSY: 'busy' };

/** Has every hint of `path` ask again what is next to the demo: a Repair &
 *  Split that ended (queue_repair_hint.js) can have left its maps there, with
 *  the demo's row kept (#1735). */
export function refreshSplitHints(path) {
  liveHints(pathKey(path)).forEach((hint) => hint.refresh?.());
}

/** The outcome for what a split or repair handler answered. */
export function jobOutcome(answer) {
  if (answer === 'cancelled') return JOB.CANCELLED;
  if (answer === ALREADY_REPAIRING) return JOB.BUSY;
  return answer === false ? JOB.FAILED : JOB.DONE;
}

/**
 * Splits `demo` with `onSplit(demo, update)`, every hint of its path showing
 * the one bar. Resolves a JOB outcome: BUSY when a split of it already runs
 * (nothing started), else how `onSplit` ended (answering false is a failed
 * split). The button and Split all run it.
 */
export async function startSplit(demo, onSplit) {
  const key = pathKey(demo.path);
  if (splitJobs.has(key)) return JOB.BUSY;
  const job = { hints: new Set(liveHints(key)), last: undefined };
  splitJobs.set(key, job);
  job.hints.forEach(beginSplitting);
  const update = (p) => {
    job.last = p;
    job.hints.forEach((h) => showSplitProgress(h, p));
  };
  try {
    return jobOutcome(await onSplit(demo, update));
  } finally {
    splitJobs.delete(key);
    job.hints.forEach(endSplitting);
  }
}

/** The "2 maps · Split" button itself. */
function splitButton(demo, onSplit, label) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'multimap-split-btn';
  btn.textContent = label ?? STRINGS.WORKSPACE.multiMapSplitButton(demo.signon_maps.length);
  btn.title = STRINGS.WORKSPACE.multiMapSplitTitle(demo.signon_maps);
  btn.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    startSplit(demo, onSplit);
  });
  return btn;
}

/** Greys out a damaged demo's Split (#15): the split can't read past the
 *  damage. Its tooltip says why, from `answer` (repair_status.js's: true,
 *  false or null while unknown): "Repair it first" while the row offers
 *  Repair & Split, else that Repair can't cut this damage out either. */
function holdForRepair(btn, demo, answer) {
  if (btn.dataset.splitting) return;
  const reason = splitDamageReason(demo, answer);
  btn.disabled = reason !== null;
  btn.title = reason ?? STRINGS.WORKSPACE.multiMapSplitTitle(demo.signon_maps);
}
