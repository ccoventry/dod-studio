// take_checks.js
// Take checks (#1084): whether each take on the Render tab is good, shown
// as a chip under its picture: OK, or a warning count, with each warning in
// the tooltip and on the contact sheet, its time in the clip, and whether
// capturing again helps or the demo itself is the reason.
//
// The backend runs one FFmpeg pass per take stream and keeps the result
// beside its pictures (`native::hlcr::take_checks`). Here, each take on the
// list is checked in turn, one at a time, after the picture pass has made
// every picture (the pictures are quick, the checks read the whole take);
// the line under the table says how far it is. Delete Take pauses it, as it
// does the pictures; a render or a capture batch stops it until it ends,
// since the pass reads a whole take and decodes it on several cores.
//
// A checked take is asked about again after a while (`RECHECK_MS`, as its
// picture is), so a video replaced while Studio is open gets a new result: the
// backend answers at once from the saved one while the take's files are the
// ones it was made from, and runs the pass again when they aren't. A check
// that failed (a video still being copied, a drive gone for a moment) is tried
// again as a failed picture is, after a wait that grows (`retryWaitMs`).
import { STRINGS } from './strings.js';
import { RECHECK_MS, previewKey, retryWaitMs } from './take_preview.js';

export const CHECK_STATE = { WAITING: 'waiting', CHECKING: 'checking', DONE: 'done', FAILED: 'failed' };

/** The error a cancelled check returns (`messages::TAKE_FRAMES_CANCELLED`). */
const CANCELLED = 'cancelled';

const secsText = (v) => (Number.isFinite(v) ? v.toFixed(1) : '?');

/** How much shorter than the longest freeze the time a take is longer by may be,
 *  and how many times as long (shorter freezes may come on top), to be put down
 *  to it: `freeze_lengths` in native's take_checks.rs, by which a still picture
 *  is. A test holds the two together. */
export const FREEZE_SLACK_SECS = 2;
export const FREEZE_LONGEST = 2;

/** Whether a take with too many frames is longer because OBS recorded on while
 *  the game stood still for `frozenMs`, its longest freeze (#2388). */
function isLongerByFreeze(f, frozenMs) {
  if (!(frozenMs > 0) || !(f.frames > f.planned_frames) || !(f.secs > 0)) return false;
  const extraSecs = f.secs * (1 - f.planned_frames / f.frames);
  const frozeSecs = frozenMs / 1000;
  return extraSecs >= frozeSecs - FREEZE_SLACK_SECS && extraSecs <= frozeSecs * FREEZE_LONGEST;
}

/** What the length finding `f` says. */
function lengthText(f, secs, frozenMs) {
  const R = STRINGS.RENDER;
  const [frames, planned] = [f.frames ?? '?', f.planned_frames ?? '?'];
  return isLongerByFreeze(f, frozenMs)
    ? R.takeCheckLengthFrozen(frames, planned, secs, secsText(frozenMs / 1000))
    : R.takeCheckLength(frames, planned, secs);
}

/** One finding as a line of text, and whether it's a warning. `frozenMs`: the
 *  take's `frozen_ms`, for an OBS take captured across a game freeze. */
export function findingLine(f, frozenMs = null) {
  const R = STRINGS.RENDER;
  const secs = secsText(f?.secs);
  const at = secsText(f?.at_secs);
  let text;
  switch (f?.check) {
    case 'black': text = R.takeCheckBlack(secs, at); break;
    case 'frozen': text = R.takeCheckFrozen(secs, at, { gameFroze: f.cause === 'capture' }); break;
    case 'holds': text = R.takeCheckHolds(f.count ?? 0, secs, at); break;
    case 'no_sound': text = R.TAKE_CHECK_NO_SOUND; break;
    case 'silent': text = R.TAKE_CHECK_SILENT; break;
    case 'clipping': text = R.takeCheckClipping(((f.share ?? 0) * 100).toFixed(1)); break;
    case 'length': text = lengthText(f, secs, frozenMs); break;
    case 'kill_outside': text = R.takeCheckKillOutside(f.count ?? 1, at, secs); break;
    case 'no_plan': text = R.TAKE_CHECK_NO_PLAN; break;
    default: return null;
  }
  // `unknown`: a check that couldn't be made, so there is no cause to name.
  const cause = f.cause === 'unknown' ? '' : f.cause === 'demo' ? R.TAKE_CHECK_CAUSE_DEMO : R.TAKE_CHECK_CAUSE_CAPTURE;
  return { text, cause, warn: !!f.warn };
}

// What the pass looks for in a game picture. A Separate HUD take's `hudcolor`
// stream is the HUD alone on black, which stands still whenever nothing on it
// changes, so there these say nothing about the capture.
const PICTURE_CHECKS = new Set(['black', 'frozen', 'holds']);

/** Whether `stream` is a take's HUD on its own; HLAE writes the name as
 *  `hudcolor` or `hudColor`, by the capture mode. */
const isHudStream = (stream) => String(stream ?? '').toLowerCase() === 'hudcolor';

/** Every finding as a line, warnings first. */
export function findingLines(result) {
  const hudOnly = isHudStream(result?.stream);
  const lines = (result?.findings || [])
    .filter((f) => !(hudOnly && PICTURE_CHECKS.has(f?.check)))
    .map((f) => findingLine(f, result.frozen_ms))
    .filter(Boolean);
  return [...lines.filter((l) => l.warn), ...lines.filter((l) => !l.warn)];
}

/** What a take with no finding is said to have: what was looked at. */
const allGood = (result) => (isHudStream(result?.stream) ? STRINGS.RENDER.TAKE_CHECK_HUD_GOOD : STRINGS.RENDER.TAKE_CHECK_ALL_GOOD);

/** What a take's chip says: `null` when there is nothing to show. */
export function checkChip(state) {
  const R = STRINGS.RENDER;
  if (!state) return null;
  if (state.status === CHECK_STATE.WAITING) return { label: '', cls: '', title: R.TAKE_CHECK_WAITING_TITLE };
  if (state.status === CHECK_STATE.CHECKING) return { label: R.TAKE_CHECK_CHECKING, cls: 'rj-check-busy', title: R.TAKE_CHECK_CHECKING_TITLE };
  if (state.status === CHECK_STATE.FAILED) return { label: R.TAKE_CHECK_FAILED, cls: 'rj-check-failed', title: R.takeCheckFailed(state.error) };
  // A take the backend gave nothing for (none to check) shows nothing.
  if (!state.result) return null;
  const lines = findingLines(state.result);
  const warnings = lines.filter((l) => l.warn).length;
  const title = lines.length
    ? lines.map((l) => `${l.warn ? '⚠ ' : ''}${l.text}${l.cause ? ` (${l.cause})` : ''}`).join('\n')
    : allGood(state.result);
  return warnings
    ? { label: R.takeCheckWarnings(warnings), cls: 'rj-check-warn', title }
    : { label: R.TAKE_CHECK_OK, cls: 'rj-check-ok', title };
}

/** The pass's progress, `null` while nothing is waiting or being checked:
 *  takes done of all, and the bar's percent, counting the part of the take
 *  being checked now. */
export function checksProgress(states, current = null) {
  const all = [...states.values()];
  const busy = all.some((s) => s.status === CHECK_STATE.WAITING || s.status === CHECK_STATE.CHECKING);
  if (!busy) return null;
  const done = all.filter((s) => s.status === CHECK_STATE.DONE || s.status === CHECK_STATE.FAILED).length;
  const part = current && current.total > 0 ? Math.min(1, current.done / current.total) : 0;
  return { done, total: all.length, pct: Math.round(((done + part) / all.length) * 100) };
}

/**
 * @param {object} deps
 * @param {(takeFolder: string, stream: string, fps: number|null) => Promise<object>} deps.check
 * @param {() => Promise<void>} deps.cancel  stops the backend check running now
 * @param {(event: string, cb: Function) => void} [deps.listen]
 * @param {() => number|null} deps.getFps  a frame sequence's rate, when the take doesn't record one
 * @param {() => boolean} [deps.isBlocked]  true while the picture pass or a render runs: no check starts
 * @param {() => boolean} [deps.mustStop]  true while a render runs: the check running now stops too
 * @param {() => void} deps.onChange  a result or the progress changed
 * @param {() => number} [deps.now]  the clock, in ms
 */
export function createTakeChecks({ check, cancel, listen, getFps, isBlocked = () => false, mustStop = () => false, onChange, now = () => Date.now() }) {
  const states = new Map();
  let running = false;
  let paused = false;
  // A capture batch is running (`capture_status`): the pass reads a whole
  // take at full speed and decodes it on several cores, which would take disk
  // and CPU from the game writing its takes, or from OBS (dropped frames).
  let capturing = false;
  let current = null;

  const held = () => paused || capturing || mustStop();
  /** Stops the check running now when it must give way. Called again on
   *  every progress event, so a cancel that reached the backend just before
   *  the check claimed its flag still stops it. */
  function yieldIfHeld() {
    if (running && current && held()) cancel().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  }

  listen?.('take_checks_progress', (event) => {
    const { take_folder: take, done, total } = event?.payload || {};
    if (!running || !current || take !== current.take) return;
    current = { ...current, done, total };
    // Progress on a take asked about again: its saved result was made from
    // other files, or there is none after a failure, so it is being checked
    // anew and what the chip said is void.
    const state = states.get(current.key);
    if (state?.recheck) state.status = CHECK_STATE.CHECKING;
    yieldIfHeld();
    onChange();
  });

  listen?.('capture_status', (event) => {
    const now = !!event?.payload?.running;
    if (now === capturing) return;
    capturing = now;
    if (capturing) {
      yieldIfHeld();
      onChange();
    } else {
      run();
    }
  });

  /** Whether a take is to be asked about again: a checked one after a while,
   *  one whose check failed after a wait that grows with each failure. */
  function dueForAnother(state) {
    const waited = now() - state.checkedAt;
    if (state.status === CHECK_STATE.DONE) return waited >= RECHECK_MS;
    return state.status === CHECK_STATE.FAILED && waited >= retryWaitMs(state.failures);
  }

  /** Lists every row's take stream, drops the ones no longer listed, marks
   *  the ones due to be asked about again (`dueForAnother`), and starts the
   *  pass when there is something to check. */
  function sync(jobs) {
    const keys = new Map();
    for (const j of jobs || []) {
      const key = previewKey(j);
      if (key && !keys.has(key)) keys.set(key, j);
    }
    for (const key of [...states.keys()]) if (!keys.has(key)) states.delete(key);
    for (const [key, j] of keys) {
      const state = states.get(key);
      if (!state) states.set(key, { status: CHECK_STATE.WAITING, take: j.take_folder, stream: j.stream_folder, failures: 0 });
      else if (dueForAnother(state)) state.recheck = true;
    }
    // A take no longer listed (another project, removed) isn't read on.
    if (running && current && !states.has(current.key)) cancel().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
    yieldIfHeld();
    run();
  }

  async function run() {
    if (running || held() || isBlocked()) return;
    running = true;
    try {
      for (;;) {
        if (held() || isBlocked()) break;
        const entry = [...states.entries()].find(([, s]) => s.status === CHECK_STATE.WAITING)
          ?? [...states.entries()].find(([, s]) => s.recheck);
        if (!entry) break;
        const [key, state] = entry;
        current = { key, take: state.take, done: 0, total: 0 };
        // A take asked about again keeps showing its result or failure, and
        // isn't counted, until the backend reports it is reading the take.
        if (!state.recheck) {
          state.status = CHECK_STATE.CHECKING;
          onChange();
        }
        try {
          state.result = (await check(state.take, state.stream, getFps())) || null;
          state.status = CHECK_STATE.DONE;
          state.error = '';
          state.failures = 0;
        } catch (err) {
          if (String(err) === CANCELLED) {
            // Checked again later: the loop's top stops while held, and goes
            // on to the next take when this one was dropped from the list.
            if (state.status === CHECK_STATE.CHECKING) {
              state.status = CHECK_STATE.WAITING;
              state.recheck = false;
            }
            continue;
          }
          state.status = CHECK_STATE.FAILED;
          state.error = String(err);
          state.failures += 1;
        }
        state.recheck = false;
        state.checkedAt = now();
      }
    } finally {
      running = false;
      current = null;
      onChange();
    }
  }

  function pause() {
    paused = true;
    if (running) cancel().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  }

  function resume() {
    paused = false;
    run();
  }

  /** Fills a row's chip for `job`, touching the DOM only when it changed. */
  function fillChip(el, job) {
    if (!el) return;
    const key = previewKey(job);
    const state = key ? states.get(key) : null;
    const chip = checkChip(state);
    const shown = chip ? `${key}|${chip.label}|${chip.cls}|${chip.title}` : '';
    if (el.dataset.shown === shown) return;
    el.dataset.shown = shown;
    el.textContent = chip?.label || '';
    el.className = `rj-check ${chip?.cls || ''}`.trim();
    el.title = chip?.title || '';
  }

  return {
    sync,
    pause,
    resume,
    run,
    fillChip,
    stateFor: (key) => states.get(key) || null,
    progress: () => checksProgress(states, current),
    isRunning: () => running,
    /** Waiting for a capture, a render or a Delete Take to end. */
    isHeld: held,
  };
}

/** The checks on the contact sheet: the list under its frames, filled when a
 *  take's picture is clicked, from what was already checked. */
function wireSheetChecks({ table, checks, modal }) {
  const list = modal?.querySelector('.take-sheet-checks');
  if (!table || !list) return;
  table.addEventListener('click', (e) => {
    const img = e.target.closest?.('img.rj-thumb');
    if (!img) return;
    const state = checks.stateFor(img.dataset.previewKey);
    const chip = checkChip(state);
    list.replaceChildren();
    if (!chip || state.status !== CHECK_STATE.DONE) {
      list.hidden = true;
      return;
    }
    const head = document.createElement('h3');
    head.textContent = STRINGS.RENDER.TAKE_SHEET_CHECKS_TITLE;
    const ul = document.createElement('ul');
    const lines = findingLines(state.result);
    if (!lines.length) {
      const li = document.createElement('li');
      li.textContent = allGood(state.result);
      ul.appendChild(li);
    }
    for (const l of lines) {
      const li = document.createElement('li');
      li.className = l.warn ? 'take-check-warn' : 'take-check-note';
      li.textContent = l.cause ? `${l.text} ` : l.text;
      if (l.cause) {
        const cause = document.createElement('span');
        cause.className = 'take-check-cause';
        cause.textContent = `(${l.cause})`;
        li.appendChild(cause);
      }
      ul.appendChild(li);
    }
    list.append(head, ul);
    list.hidden = false;
  });
}

/**
 * The Render tab's take checks, wired to its table: each row's chip
 * (`.rj-check`), the progress line and the contact sheet's list.
 * `render_pane.js` hands it the rows (`sync`), pauses it around a Delete
 * Take, and calls `run` when the picture pass finishes.
 */
export function startTakeChecks({ check, cancel, listen, getJobs, getFps, isBlocked, mustStop }) {
  const tbody = document.querySelector('#render-jobs-tbody');
  const progressWrap = document.querySelector('#render-take-checks-progress');
  const checks = createTakeChecks({
    check,
    cancel,
    listen,
    getFps,
    isBlocked,
    mustStop,
    onChange: () => {
      tbody?.querySelectorAll('tr[data-job-id]').forEach((row) => {
        const job = (getJobs() || []).find((j) => j.id === row.dataset.jobId);
        if (job) checks.fillChip(row.querySelector('.rj-check'), job);
      });
      // Waiting behind the pictures, a render or a capture is not checking yet.
      const p = isBlocked?.() || checks.isHeld() ? null : checks.progress();
      if (!progressWrap) return;
      progressWrap.style.display = p ? 'flex' : 'none';
      if (!p) return;
      const fill = progressWrap.querySelector('.progress-bar-fill');
      if (fill) fill.style.width = `${p.pct}%`;
      const label = progressWrap.querySelector('#render-take-checks-progress-label');
      if (label) label.textContent = STRINGS.RENDER.takeChecksProgress(p.done, p.total);
    },
  });
  wireSheetChecks({
    table: document.querySelector('#render-jobs-table'),
    checks,
    modal: document.querySelector('#take-sheet-modal'),
  });
  return checks;
}
