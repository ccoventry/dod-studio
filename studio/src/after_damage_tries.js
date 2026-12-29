// after_damage_tries.js
// What a repair of the damaged demos on show would bring back (#2299). A demo
// damaged partway is scanned only up to its first gap (#811), so its list ends
// there; native tries the repair in memory, writing nothing, and lists the
// highlights after the gap (after_damage_cmd.rs). It takes seconds, so it runs in
// the background and its answer is kept for as long as the demo's scan is: a
// rescan makes a new `damage`, which is what an answer is filed under.
//
// Only the open demo is tried, only while its Repair is offered and untried
// (queue_repair_hint.js), and never during a batch or a scan, which need the
// processor and the memory: a read demo holds many times its size.
// The highlights stay out of `demo.streaks`, so nothing can tick, mark, review
// or capture one: their ticks are of a file that isn't written.
//
// A demo damaged in its second map or a later one isn't tried: only the first map's
// highlights are listed, and those are whole. The clock starts over with each map, so
// the damage's time says nothing of them either.

import { isMultiMapDemo } from './queue_multimap.js';

/** Where a try stands. */
export const TRY = Object.freeze({ LOOKING: 'looking', FOUND: 'found', UNREADABLE: 'unreadable', FAILED: 'failed' });

/** How often a try that waits or runs looks whether something has begun or ended that it
 *  gives way to. Asked, as a start of a batch that is called off tells nobody. */
const BUSY_CHECK_MS = 500;

/**
 * @param {object} deps
 *   look({ tryId, path, damageSecs }) resolves `{ tickrate, maps, streaks }`, or null
 *   when nothing after the damage can be read or it was stopped, and rejects when the
 *   file can't be read; stop(tryId) stops one; isBusy() whether a batch or a scan runs
 *   or starts. `firstId` numbers the tries: the clock, so a page loaded again doesn't
 *   use an id twice.
 * @returns {{ hear, show, of, isRepairing, progress, onChange }}
 */
export function createAfterDamageTries({ look, stop, isBusy = () => false, firstId = Date.now() }) {
  // By the demo's `damage`: `{ demo, offer, tried, tryId, triedPath, answer }`.
  const entries = new WeakMap();
  const listeners = [];
  let shown = [];
  let nextId = firstId;
  let timer = null;

  const entryOf = (demo) => (demo?.damage ? entries.get(demo.damage) : null);
  const tell = (entry) => listeners.forEach((listener) => listener(entry.demo));
  const isWanted = (entry) => entry.offer === 'offered' && !entry.tried && !isMultiMapDemo(entry.demo);
  /** What there is to say of a demo (`of`). */
  const said = (entry) => (isWanted(entry) || entry.offer === 'running' ? entry.answer : null);
  const entriesShown = () => shown.map(entryOf).filter(Boolean);
  /** The tries on show that wait or run. */
  const unsettled = () => entriesShown().filter((entry) => isWanted(entry) && (!entry.answer || entry.tryId !== null));

  function settle(entry, tryId, answer) {
    // Stopped since: its place is empty or another try's.
    if (entry.tryId !== tryId) return;
    entry.tryId = null;
    entry.answer = answer;
    tell(entry);
    watch();
  }

  function start(entry) {
    // The word on a demo's Repair can come after another was opened.
    if (!shown.includes(entry.demo) || entry.answer || !isWanted(entry) || isBusy()) return;
    const tryId = nextId++;
    entry.tryId = tryId;
    entry.answer = { status: TRY.LOOKING, fraction: 0 };
    const { path, damage } = entry.demo;
    entry.triedPath = path;
    look({ tryId, path, damageSecs: damage.read_up_to_secs })
      .then((found) => (found ? { status: TRY.FOUND, ...found } : { status: TRY.UNREADABLE }))
      // ipc_bridge.js reported it. The list then says what it says without a try.
      .catch(() => ({ status: TRY.FAILED }))
      .then((answer) => settle(entry, tryId, answer));
  }

  function stopTry(entry) {
    if (entry.tryId === null) return;
    stop(entry.tryId);
    entry.tryId = null;
    entry.answer = null;
  }

  function giveWayOrGoOn() {
    const busy = isBusy();
    unsettled().forEach((entry) => {
      if (busy === (entry.tryId === null)) return;
      if (busy) stopTry(entry);
      else start(entry);
      tell(entry);
    });
    watch();
  }

  /** Keeps the timer for as long as a try on show waits or runs. */
  function watch() {
    const isNeeded = unsettled().length > 0;
    if (isNeeded === (timer !== null)) return;
    if (!isNeeded) clearInterval(timer);
    timer = isNeeded ? setInterval(giveWayOrGoOn, BUSY_CHECK_MS) : null;
  }

  return {
    /** `demo`'s Repair button now offers `offer`, and `tried` is what its last
     *  repair came to (queue_repair_hint.js's onOffer). Starts its try, or stops the
     *  one a repair makes pointless. */
    hear(demo, offer, tried) {
      const entry = entryOf(demo) ?? { offer: null, tryId: null, triedPath: null, answer: null };
      const had = entry.offer;
      const saidBefore = said(entry);
      // Each redraw of the list asks again; the last answer stands meanwhile.
      if (offer === 'checking' && had) return;
      Object.assign(entry, { demo, offer, tried });
      entries.set(demo.damage, entry);
      if (!isWanted(entry)) stopTry(entry);
      start(entry);
      // A repair run elsewhere ends with the offer as it was, and takes the answer away.
      if (had !== offer || saidBefore !== said(entry)) tell(entry);
      watch();
    },
    /** The demos on show now: a try of any other is stopped. One whose file couldn't be
     *  read is tried again when it is opened again, or was found at another path. */
    show(demos) {
      const before = shown;
      entriesShown().filter(({ demo }) => !demos.includes(demo)).forEach(stopTry);
      shown = demos;
      entriesShown()
        .filter(({ demo, triedPath, answer }) => answer?.status === TRY.FAILED && (!before.includes(demo) || demo.path !== triedPath))
        .forEach((entry) => { entry.answer = null; });
      watch();
    },
    /** `{ status, fraction?, tickrate?, maps?, streaks? }` for `demo`, or null while there is
     *  nothing to say: not tried, or Repair isn't what brings them back any more. */
    of(demo) {
      const entry = entryOf(demo);
      return entry ? said(entry) : null;
    },
    /** Whether a repair of `demo` runs. */
    isRepairing: (demo) => entryOf(demo)?.offer === 'running',
    /** An `after_damage_progress` event's payload. */
    progress({ try_id: tryId, fraction }) {
      const entry = entriesShown().find((e) => e.tryId === tryId);
      if (!entry) return;
      entry.answer = { status: TRY.LOOKING, fraction };
      tell(entry);
    },
    /** Calls `listener(demo)` when what there is to say of `demo` changes. */
    onChange: (listener) => { listeners.push(listener); },
  };
}
