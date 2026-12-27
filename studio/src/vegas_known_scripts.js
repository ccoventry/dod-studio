// vegas_known_scripts.js
// Remembers which VEGAS scripts the user has been shown, so the Add Scripts to
// VEGAS… window and its button can mark the ones an update added as New until
// the user has seen them (part of #2067). Kept in this viewer's storage, like
// the What's new toast's last version (whats_new.js). Which scripts are new is
// vegas_scripts_logic.js's rule; when they count as shown is
// vegas_script_install.js's.

import { SCRIPTS_BEFORE_NEW_MARK } from './vegas_scripts_logic.js';

const KNOWN_KEY = 'dodstudio.vegasScripts.knownIds';

/**
 * Returns `{ ids, remember }` over `storage` (a localStorage-like object).
 * `ids()` is the array of ids the user was shown: the stored ones, or
 * SCRIPTS_BEFORE_NEW_MARK when none can be read. `remember(scripts)` adds each
 * script's id and saves them. Storage that can't be read or written only
 * costs the reminder: the ids still hold until Studio closes, and a script
 * may be marked New again at the next start.
 */
export function createVegasKnownScripts(storage) {
  const known = new Set(readStored());

  function readStored() {
    try {
      const saved = JSON.parse(storage?.getItem(KNOWN_KEY) ?? 'null');
      return Array.isArray(saved) ? saved : SCRIPTS_BEFORE_NEW_MARK;
    } catch {
      return SCRIPTS_BEFORE_NEW_MARK;
    }
  }

  function remember(scripts) {
    const added = (scripts || []).filter((s) => !known.has(s.id));
    if (added.length === 0) return;
    added.forEach((s) => known.add(s.id));
    try {
      storage?.setItem(KNOWN_KEY, JSON.stringify([...known]));
    } catch {
      // Only the reminder: see above.
    }
  }

  return { ids: () => [...known], remember };
}
