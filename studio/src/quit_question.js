// quit_question.js
// The question before anything ends Studio while work runs: closing the
// window, installing an update and restarting ask the same one, about the same
// list (running_work.js), in one window that names each thing and says what
// becomes of it. Work is only stopped on the user's yes. Studio then waits for
// it to stop, or to finish where stopping half way would be worse, and offers
// to go anyway when that takes long (#1553's Convert, which started this).
//
// A capture batch has a question of its own (batch_close_prompt.js), since the
// game can go on capturing without Studio.

import { getRenderJobs, logFrontendEvent } from './ipc_bridge.js';
import { runningWork, setEnding } from './running_work.js';
import { STRINGS } from './strings.js';
import { dismissThemedConfirm, themedConfirm, wouldStayUnanswered } from './themed_confirm.js';
import { ENDS, WORK_KINDS } from './work_commands.js';

/** The ways Studio ends, as STRINGS.QUIT.WAYS names them. */
export const QUIT_WAY = Object.freeze({ CLOSE: 'close', INSTALL: 'install', RESTART: 'restart' });

/** How long Studio waits before it offers to go anyway. */
const GO_ANYWAY_AFTER_MS = 10000;
/** How often the wait looks at what still runs. */
const LOOK_MS = 100;

const delay = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/** How many of the render rows `jobs` (get_render_jobs) are rendering now. */
export function countRendering(jobs) {
  return (jobs ?? []).filter((job) => job.status === 'Rendering').length;
}

/**
 * The question's list: one `{ kind, names, count }` per kind of work in
 * `work` (runningWork), in work_commands.js's order, with `rendering` renders.
 * Work that is part of other work on the list is left out: the finish step
 * while its renders run, and a session rescan's own scan. Pure.
 */
export function workItems(work, rendering = 0) {
  const byKind = new Map();
  if (rendering > 0) byKind.set('render', { kind: 'render', names: [], count: rendering });
  const rescans = work.some(({ kind }) => kind === 'rescanRecent');
  for (const { kind, name } of work) {
    if ((kind === 'finish' && rendering > 0) || (kind === 'scan' && rescans)) continue;
    if (!byKind.has(kind)) byKind.set(kind, { kind, names: [], count: 0 });
    const item = byKind.get(kind);
    item.count += 1;
    if (name && !item.names.includes(name)) item.names.push(name);
  }
  const order = Object.keys(WORK_KINDS);
  return [...byKind.values()].sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind));
}

/** Which of the question's three wordings `items` get: something stops,
 *  everything only finishes first, or nothing runs and only typed text goes. */
function toneOf(items) {
  const ends = items.map(({ kind }) => WORK_KINDS[kind]);
  if (ends.every((end) => end === ENDS.UNSAVED)) return 'unsaved';
  return ends.every((end) => end === ENDS.FINISHED) ? 'finishes' : 'stops';
}

/** Work Studio waits for: what stops, and what finishes. */
const waitedFor = ({ kind }) => WORK_KINDS[kind] === ENDS.STOPPED || WORK_KINDS[kind] === ENDS.FINISHED;

/** The work whose own scan is let finish while it runs: a queue Split or Repair
 *  scans what it wrote into the queue and moves the demo's marks onto it, and a
 *  session rescan saves the session it is on. */
const SCANS_ITSELF = ['split', 'repair', 'rescanRecent'];
const isJobScan = (entry, work) => entry.kind === 'scan' && work.some(({ kind }) => SCANS_ITSELF.includes(kind));

// One question at a time: the title bar's X can be clicked again under it.
let asking = false;

/** Whether a press still has its question, or its wait for the work, open. */
export function isAskingAboutWork() {
  return asking;
}

/**
 * Asks about everything running, for Studio to end by `way` (QUIT_WAY).
 * Resolves true at once when nothing runs, or once the work the user let go
 * has stopped or finished (or they went anyway); false when Studio stays open.
 * Work that begins after the question is a new question.
 */
export async function confirmRunningWork(way, {
  work = runningWork,
  fetchJobs = getRenderJobs,
  confirm = themedConfirm,
  dismiss = dismissThemedConfirm,
  staysUnanswered = wouldStayUnanswered,
  wait = delay,
  now = Date.now,
  goAnywayAfterMs = GO_ANYWAY_AFTER_MS,
  log = logFrontendEvent,
} = {}) {
  if (asking) return false;
  asking = true;
  const Q = STRINGS.QUIT;
  const words = Q.WAYS[way];
  const allowed = new Set();
  // A render list that can't be read must never keep Studio from closing.
  const listNow = async () => workItems(work(), countRendering(await fetchJobs().catch(() => null)))
    .filter(({ kind }) => !allowed.has(kind));

  /** Stops what `allowed` names and waits for it. False: the user kept Studio
   *  open after all, when it took too long. */
  async function letGo() {
    const askedToStop = new Set();
    const left = () => work().filter((entry) => allowed.has(entry.kind) && waitedFor(entry));
    let gone = false;
    const ended = (async () => {
      // Quiet at two looks in a row: one step of a job can end just before
      // its next begins.
      for (let quiet = 0; quiet < 2 && !gone;) {
        const entriesLeft = left();
        for (const entry of entriesLeft) {
          if (!entry.stop || askedToStop.has(entry) || isJobScan(entry, entriesLeft)) continue;
          askedToStop.add(entry);
          Promise.resolve().then(entry.stop).catch((err) => log(Q.stopFailedLog(entry.kind, err)));
        }
        quiet = entriesLeft.length === 0 ? quiet + 1 : 0;
        await wait(LOOK_MS);
      }
      return 'ended';
    })();
    if (left().length === 0) return ended.then(() => true);
    const began = now();
    // A wait the code ends: no buttons until going anyway is offered.
    confirm(words.WAITING, { title: Q.WAITING_TITLE, hideConfirm: true, hideCancel: true });
    if (await Promise.race([ended, wait(goAnywayAfterMs).then(() => 'slow')]) === 'slow') {
      // The wait above, or a question that work opened over it meanwhile.
      if (staysUnanswered()) dismiss(false);
      const still = workItems(left());
      const answer = confirm(Q.SLOW, {
        title: Q.WAITING_TITLE,
        details: still.map((item) => ({ primary: Q.itemLine(item) })),
        confirmLabel: words.ANYWAY_BUTTON,
        cancelLabel: words.STAY_BUTTON,
        destructive: true,
        replacedAnswer: false,
      });
      const how = await Promise.race([ended, answer]);
      log(Q.waitedLog(now() - began, how));
      if (how !== 'ended') {
        gone = true;
        return how;
      }
    }
    dismiss(false);
    return true;
  }

  let go = false;
  try {
    for (;;) {
      const items = await listNow();
      if (items.length === 0) break;
      // A question already open that would wait for its answer for good once
      // this one takes its place is answered no, as its Cancel would. Then the
      // list is read again, since that no can end the work that asked. One that
      // knows it was replaced is left to it: a no would be kept as the user's.
      if (staysUnanswered()) {
        dismiss(false);
        await wait(0);
        continue;
      }
      const tone = toneOf(items);
      const yes = await confirm(words.message[tone], {
        title: Q.TITLE[tone],
        details: items.map((item) => ({ primary: Q.itemLine(item), secondary: Q.WORK[item.kind].after })),
        confirmLabel: words.goButton[tone],
        cancelLabel: words.STAY_BUTTON,
        // Red where the yes throws something away; work that finishes first
        // loses nothing.
        destructive: tone !== 'finishes',
        // Work goes on under the question, and can ask one of its own: Studio
        // then stays open, and the next press asks again.
        replacedAnswer: false,
      });
      log(Q.askedLog(way, items.map(({ kind }) => kind), yes));
      if (!yes) return false;
      items.forEach(({ kind }) => allowed.add(kind));
      setEnding(true);
      if (!(await letGo())) return false;
    }
    go = true;
    // With nothing running too: nothing starts behind the questions after this.
    setEnding(true);
    return true;
  } finally {
    asking = false;
    if (!go) setEnding(false);
  }
}
