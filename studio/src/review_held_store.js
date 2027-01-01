// review_held_store.js
// What the game holds of the last review's highlights (review_queue.js's
// heldByGame), kept across a restart of Studio: the game plays on and keeps its
// answers, and the next review started in it brings them. Without this an old
// answer can't be told from a change made in Studio since.

const KEY = 'review_held_by_game';

/** The kept map, empty when there is none or it can't be read. Each highlight in it is
 *  `isKept`: its row comes from the last save, which can be from before any of its lines. */
export function readHeld(storage = globalThis.localStorage) {
  try {
    const held = JSON.parse(storage?.getItem(KEY) ?? '[]');
    return new Map(held.map(([key, values]) => [key, { ...values, isKept: true }]));
  } catch {
    return new Map();
  }
}

/** Keeps `held` in place of the last one. When it can't be kept, applyReviewEdit
 *  takes the highlights as ones it knows nothing of, and Studio's work stays. */
export function keepHeld(held, storage = globalThis.localStorage) {
  try {
    storage?.setItem(KEY, JSON.stringify([...held]));
  } catch {
    // See above. The last review's would be wrong for this one.
    try { storage?.removeItem(KEY); } catch { /* the storage is blocked */ }
  }
}
