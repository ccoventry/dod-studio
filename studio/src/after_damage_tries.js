// after_damage_tries.js
// What a repair of the damaged demos on show would bring back (#2299). A demo
// damaged partway is scanned only up to its first gap (#811), so its list ends
// there; native tries the repair in memory, writing nothing, and lists the
// highlights after the gap (after_damage_cmd.rs). It takes seconds, so it runs in
// the background and its answer is kept for as long as the demo's scan is: a
// rescan makes a new `damage`, which is what an answer is filed under.
//
// Only the open demo is tried, only while its Repair is offered and untried
// (queue_repair_hint.js), and never during a batch, which needs the processor.
// The highlights stay out of `demo.streaks`, so nothing can tick, mark, review
// or capture one: their ticks are of a file that isn't written.

/** Where a try stands. */
export const TRY = Object.freeze({ LOOKING: 'looking', FOUND: 'found', UNREADABLE: 'unreadable' });

/**
 * @param {object} deps
 *   look({ tryId, path, damageSecs }) resolves `{ tickrate, streaks }`, or null when
 *   nothing after the damage can be read or it was stopped; stop(tryId) stops
 *   one; isHeld() whether a batch runs or starts. `firstId` numbers the tries: the
 *   clock, so a page loaded again doesn't use an id twice.
 * @returns {{ hear, show, of, isRepairing, progress, batchChanged, onChange }}
 */
export function createAfterDamageTries({ look, stop, isHeld = () => false, firstId = Date.now() }) {
  // By the demo's `damage`: `{ demo, offer, tried, tryId, answer }`.
  const entries = new WeakMap();
  const listeners = [];
  let shown = [];
  let nextId = firstId;

  const entryOf = (demo) => (demo?.damage ? entries.get(demo.damage) : null);
  const tell = (entry) => listeners.forEach((listener) => listener(entry.demo));
  const isWanted = (entry) => entry.offer === 'offered' && !entry.tried;

  function settle(entry, tryId, answer) {
    // Stopped since: its place is empty or another try's.
    if (entry.tryId !== tryId) return;
    entry.tryId = null;
    entry.answer = answer;
    tell(entry);
  }

  function start(entry) {
    if (entry.answer || !isWanted(entry) || isHeld()) return;
    const tryId = nextId++;
    entry.tryId = tryId;
    entry.answer = { status: TRY.LOOKING, fraction: 0 };
    const { path, damage } = entry.demo;
    look({ tryId, path, damageSecs: damage.read_up_to_secs })
      .then((found) => (found ? { status: TRY.FOUND, ...found } : { status: TRY.UNREADABLE }))
      // ipc_bridge.js reported it. The list then says what it says without a try.
      .catch(() => ({ status: TRY.UNREADABLE }))
      .then((answer) => settle(entry, tryId, answer));
  }

  function stopTry(entry) {
    if (!entry?.tryId) return;
    stop(entry.tryId);
    entry.tryId = null;
    entry.answer = null;
  }

  const entriesShown = () => shown.map(entryOf).filter(Boolean);

  return {
    /** `demo`'s Repair button now offers `offer`, and `tried` is what its last
     *  repair came to (queue_repair_hint.js's onOffer). Starts its try, or stops the
     *  one a repair makes pointless. */
    hear(demo, offer, tried) {
      const entry = entryOf(demo) ?? { offer: null, tryId: null, answer: null };
      const had = entry.offer;
      // Each redraw of the list asks again; the last answer stands meanwhile.
      if (offer === 'checking' && had) return;
      Object.assign(entry, { demo, offer, tried });
      entries.set(demo.damage, entry);
      if (!isWanted(entry)) stopTry(entry);
      start(entry);
      if (had !== offer) tell(entry);
    },
    /** The demos on show now: a try of any other is stopped. */
    show(demos) {
      entriesShown().filter(({ demo }) => !demos.includes(demo)).forEach(stopTry);
      shown = demos;
    },
    /** `{ status, fraction?, tickrate?, streaks? }` for `demo`, or null while there is
     *  nothing to say: not tried, or Repair isn't what brings them back any more. */
    of(demo) {
      const entry = entryOf(demo);
      return entry && (isWanted(entry) || entry.offer === 'running') ? entry.answer : null;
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
    /** A batch started or ended: the tries give way to it, then start over. */
    batchChanged(isRunning) {
      entriesShown().forEach((entry) => {
        if (isRunning) stopTry(entry);
        else start(entry);
        tell(entry);
      });
    },
    /** Calls `listener(demo)` when what there is to say of `demo` changes. */
    onChange: (listener) => { listeners.push(listener); },
  };
}
