// running_work.js
// The one list of what Studio is doing that its end would cut short. Closing
// the window, installing an update and restarting all ask from it
// (quit_question.js), so work on it is asked about by every way out at once.
//
// Most of it gets here by itself: ipc_bridge.js sends every backend call
// through trackCommand, which notes the ones work_commands.js calls work from
// the call to its answer. Work that spans several calls holds its place with
// holdWork, and a feature that keeps its own running flag is asked with
// watchWork.

import { ASKED_COMMANDS, WORK_KINDS } from './work_commands.js';
import { fileNameOf } from './path_display.js';

/** The calls and holds under way, `{ kind, name, stop }` each, in the order
 *  they began. */
let entries = [];
/** The features asked each time, `{ kind, isRunning, stop }`. */
const watched = [];
/** What each area saves at once when Studio is about to end (saveBeforeEnd). */
const saves = [];
let ending = false;

function known(kind) {
  if (!(kind in WORK_KINDS)) throw new Error(`work_commands.js has no kind of work called ${kind}`);
  return kind;
}

/**
 * Notes work of `kind` that takes more than one backend call, from now until
 * the function it returns is called; call that in a `finally`. `name` is the
 * file or map it is on, for the question to name; `stop()` asks it to stop,
 * for work whose running call has no cancel of its own.
 */
export function holdWork(kind, { name = null, stop = null } = {}) {
  const entry = { kind: known(kind), name, stop };
  entries.push(entry);
  return () => { entries = entries.filter((e) => e !== entry); };
}

/** Asks `isRunning()` for work of `kind` each time the list is read. */
export function watchWork(kind, isRunning, stop = null) {
  watched.push({ kind: known(kind), name: null, isRunning, stop });
}

/** Has `save` run as Studio is about to end, for edits an area saves a moment
 *  after they are made. */
export function saveBeforeEnd(save) {
  saves.push(save);
}

/** The file or map a call is on, from its arguments. */
function nameIn(args) {
  if (typeof args?.mapName === 'string') return args.mapName;
  return typeof args?.path === 'string' ? fileNameOf(args.path) : null;
}

/** Sends `command` to the backend with `send(command, args, ...more)`, on the
 *  list until it answers if it is work. */
export function trackCommand(send, command, ...sent) {
  const work = Object.hasOwn(ASKED_COMMANDS, command) ? ASKED_COMMANDS[command] : null;
  if (!work) return send(command, ...sent);
  const [args] = sent;
  const stop = work.stop ? () => send(work.stop.command, work.stop.args(args ?? {})) : null;
  const end = holdWork(work.kind, { name: nameIn(args), stop });
  const answer = (async () => send(command, ...sent))();
  // Both ways, so the call's own rejection stays its caller's.
  answer.then(end, end);
  return answer;
}

/** What is under way now: `{ kind, name, stop }` each. Several can be of one
 *  kind: a queue Split and the call that writes its pieces. */
export function runningWork() {
  return [...entries, ...watched.filter(runsNow)];
}

// The kinds whose flag could not be read, each logged once.
const unreadable = new Set();

/** A feature whose flag can't be read must not keep Studio from closing. */
function runsNow({ kind, isRunning }) {
  try {
    return isRunning();
  } catch (err) {
    // Once: the wait before Studio ends looks ten times a second.
    if (!unreadable.has(kind)) console.error(`Could not tell whether ${kind} is running:`, err);
    unreadable.add(kind);
    return false;
  }
}

/** Whether Studio is on its way out with the user's yes: a run over several
 *  demos or maps starts no further one, and no batch starts. */
export function isEnding() {
  return ending;
}

/** Set by quit_question.js on the yes, and cleared when Studio stays open. */
export function setEnding(on) {
  ending = !!on;
}

/** Puts what the user typed where the app reads it: a focused field hands
 *  over on leaving it, and the edits that wait a moment to be saved are saved
 *  now. Never rejects: each area reports its own failed save. */
export async function saveTyped() {
  globalThis.document?.activeElement?.blur?.();
  await Promise.allSettled(saves.map(async (save) => save()));
}

/** Empties the list; for tests. */
export function resetRunningWork() {
  entries = [];
  watched.length = 0;
  saves.length = 0;
  ending = false;
}
