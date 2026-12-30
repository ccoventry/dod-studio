// cached_check.js
// A question asked of the backend about one demo, whose answer is kept for a
// short while: the queue redraws its rows on every search, filter, sort and
// scan, and each redraw asks again. Two checks of one demo at once share one
// call, and a failed call answers null and is not remembered, so the caller
// keeps what it shows by default. A demo is one demo however its path is
// spelled (either slash, any case), so its answer is found under any spelling;
// the backend is asked with the path as given. Used by split_status.js
// (already split?) and repair_status.js (anything for Repair to cut out?).

import { pathKey } from './path_display.js';

/**
 * @param {object} deps
 *   ask(key, ...args) resolves the backend's answer for `key` (a demo path);
 *   keepMs how long an answer is reused before asking again;
 *   now() the clock in ms (tests pass their own).
 * @returns {{ last(key): any, check(key, ...args): Promise<any>, remember(key, answer): void, drop(key): void, forget(key): void, onForgotten(listener): void }}
 *   `last` is the answer already known for `key`, or null; `check` resolves
 *   a fresh one (or the last, while it is under `keepMs` old), and null when
 *   the backend could not tell; `remember` stores an answer learned another
 *   way (a repair's own verdict), as if a check had just returned it;
 *   `drop` drops the answer when something changed it, with the check under
 *   way, whose answer may be the old one, for a caller whose own work ends in
 *   a redraw or refresh that asks again; `forget` does it and tells each
 *   `onForgotten` listener the `key` (a split ended), so what shows the answer
 *   can ask again.
 */
export function createCachedCheck({ ask, keepMs, now = () => Date.now() }) {
  const known = new Map(); // pathKey -> { answer, at }
  const pending = new Map(); // pathKey -> Promise
  const listeners = new Set();

  function last(key) {
    return known.get(pathKey(key))?.answer ?? null;
  }

  function remember(key, answer) {
    known.set(pathKey(key), { answer, at: now() });
  }

  function drop(key) {
    known.delete(pathKey(key));
    pending.delete(pathKey(key));
  }

  function forget(key) {
    drop(key);
    listeners.forEach((listener) => listener(key));
  }

  function check(key, ...args) {
    const id = pathKey(key);
    if (pending.has(id)) return pending.get(id);
    const entry = known.get(id);
    if (entry && now() - entry.at < keepMs) return Promise.resolve(entry.answer);
    const call = Promise.resolve()
      .then(() => ask(key, ...args))
      .then((answer) => {
        // Not one asked before a `drop`: it may say what no longer holds.
        if (pending.get(id) === call) remember(key, answer);
        return answer;
      })
      // A demo that can't be read now keeps its default; nothing to remember.
      .catch(() => null)
      .finally(() => { if (pending.get(id) === call) pending.delete(id); });
    pending.set(id, call);
    return call;
  }

  return { last, check, remember, drop, forget, onForgotten: (listener) => { listeners.add(listener); } };
}
