// watch_in_game_logic.js
// The decisions behind Watch in Game and Test Capture (#2113), kept apart
// from the DOM so they are unit-tested: the payload each sends, what each
// progress step says, and which commands the Watch hint names.

import { STRINGS } from './strings.js';

/** The event a Highlight Details card's Try button sends (detail_pane.js). */
export const TRY_EVENT = 'highlight-try';
/** Sent when a Watch in Game or a Test Capture starts or ends: isTryBusy() is another. */
export const TRY_BUSY_EVENT = 'highlight-try-busy';

/** Commands that show only in a recording, not on screen (#2096's finding);
 *  mirrors `native::patch::watch_batch::RECORDING_ONLY_PREFIXES` (a Rust test checks). */
const RECORDING_ONLY_PREFIXES = ['mirv_movie_', 'mirv_matte_'];

/** The 1 s record window of a Test Capture, half before the first kill, half after. */
export const TEST_HALF_WINDOW_SECONDS = 0.5;

/** The user's Initial and Scheduled Commands that show only in a recording,
 *  each once, as the Watch hint names them. */
export function recordingOnlyCommands(initCommands = [], customCommands = []) {
  const found = [];
  const all = [...initCommands, ...customCommands.map((c) => c?.command || '')];
  for (const raw of all) {
    const command = String(raw || '').trim();
    if (RECORDING_ONLY_PREFIXES.some((p) => command.startsWith(p)) && !found.includes(command)) {
      found.push(command);
    }
  }
  return found;
}

/** Watch in Game's payload: the capture batch's settings and one highlight.
 *  The backend plans it in its own scratch session and records nothing. */
export function watchPayload(settings, streak) {
  return {
    ...settings,
    streaks: [streak],
    reuse_game_pid: null,
  };
}

/** A Test Capture's session folder starts with this; mirrors
 *  `native::hlcr::test_capture::SESSION_PREFIX` (a Rust test checks). */
const TEST_SESSION_PREFIX = 'test_capture_';

/** `test_capture_YYYYMMDD_HHMMSS` for `date`: the session, and so the
 *  folder, a Test Capture records into (`native::hlcr::test_capture`). */
export function testSessionId(date = new Date()) {
  const p = (n) => String(n).padStart(2, '0');
  return `${TEST_SESSION_PREFIX}${date.getFullYear()}${p(date.getMonth() + 1)}${p(date.getDate())}_${p(date.getHours())}${p(date.getMinutes())}${p(date.getSeconds())}`;
}

/** Test Capture's payload: the capture batch of one highlight cut to its
 *  first kill (the kill range's first, `start_index`) with a 1 s record
 *  window around it, in a session of its own. No highlight ids and no
 *  project: its takes must never be mapped back to the highlight. */
export function testCapturePayload(settings, streak, date = new Date()) {
  const first = Number.isInteger(streak.start_index) ? streak.start_index : 0;
  return {
    ...settings,
    streaks: [{ ...streak, end_index: first }],
    record_start_lead: TEST_HALF_WINDOW_SECONDS,
    record_stop_trail: TEST_HALF_WINDOW_SECONDS,
    session_id: testSessionId(date),
    streak_uids: [],
    project_path: null,
    reuse_game_pid: null,
  };
}

let tryBusy = false;

/** Whether a Watch in Game or Test Capture is starting or following its
 *  game: the rows draw their Try buttons disabled meanwhile. */
export function isTryBusy() {
  return tryBusy;
}

export function setTryBusy(value) {
  tryBusy = value === true;
}

let hintSource = null;

/** Sets where the rows' Try hints read the Capture tab's commands and mode
 *  from (watch_in_game.js): `() => ({ initCommands, customCommands, captureMode })`. */
export function setTryHintSource(source) {
  hintSource = source;
}

/** What the rows' Try buttons say: `{ recordingOnly, obsMode }`, from the
 *  Capture tab as it is now. */
export function tryButtonHint() {
  const s = hintSource ? hintSource() : null;
  return {
    recordingOnly: recordingOnlyCommands(s?.initCommands || [], s?.customCommands || []),
    obsMode: s?.captureMode === 'obs',
  };
}

/** The tooltip of a row's Try button, `'watch'` or `'test'`: the Watch hint
 *  names the recording-only commands, both name OBS mode's limit. */
export function tryButtonTitle(action) {
  const hint = tryButtonHint();
  return action === 'watch'
    ? STRINGS.WATCH_IN_GAME.watchTitle(hint.recordingOnly, hint.obsMode)
    : STRINGS.WATCH_IN_GAME.testTitle(hint.obsMode);
}

/** The steps a watch shows, in order, for its bar. */
const STEPS = ['planning', 'starting_game', 'sending', 'loading', 'seeking', 'at_pre_roll'];

/** What a `watch_progress` event shows: `{ text, done, total, ended, kind }`.
 *  `ended` is true for the last event of a watch; `kind` is the toast type
 *  for an end. */
export function watchStep(event) {
  const W = STRINGS.WATCH_IN_GAME;
  const stage = event?.stage;
  const total = STEPS.length;
  const at = (name) => STEPS.indexOf(name) + 1;
  switch (stage) {
    case 'planning': return { text: W.STEP_PLANNING, done: at('planning'), total, ended: false };
    case 'starting_game': return { text: W.STEP_STARTING_GAME, done: at('starting_game'), total, ended: false };
    case 'sending': return { text: W.STEP_SENDING, done: at('sending'), total, ended: false };
    case 'loading': return { text: W.STEP_LOADING, done: at('loading'), total, ended: false };
    case 'seeking': return { text: W.STEP_SEEKING, done: at('seeking'), total, ended: false };
    case 'at_pre_roll': return { text: W.atPreRoll(Number(event.seconds) || 0), done: total, total, ended: true, kind: 'success' };
    case 'problem': return { text: W.problem(event.why || ''), done: null, total, ended: true, kind: 'error' };
    case 'failed': return { text: W.failed(event.why || ''), done: null, total, ended: true, kind: 'error' };
    case 'gave_up': return { text: W.GAVE_UP, done: null, total, ended: true, kind: 'warning' };
    case 'game_closed': return { text: W.GAME_CLOSED, done: null, total, ended: true, kind: 'warning' };
    // A capture, a review or another watch took the game over: no toast.
    case 'stopped': return { text: W.STOPPED, done: null, total, ended: true, kind: null };
    default: return null;
  }
}

/** The first captured take of a Test Capture's `test_capture_takes_verified`
 *  payload: its folder, or null when none landed. */
export function landedTestTake(takes) {
  const block = (takes?.blocks || []).find((b) => b?.captured && b?.take_folder);
  return block ? block.take_folder : null;
}
