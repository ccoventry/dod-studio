// vegas_new_script_notice.js
// Points out, once, a VEGAS script an update added that the user doesn't
// have (#2310's question, part of #2067). The Add Scripts to VEGAS… window
// ticks nothing new by itself once any script is installed, and not everyone
// reads the release notes, so the first start that finds such a script shows
// a toast with a button that opens the window with it ticked. The ids the
// user was already shown are remembered in this viewer's storage, like the
// What's new toast's last version (whats_new.js), so each new script is
// pointed out once and not at every start. Someone with none of Studio's
// scripts sees nothing. The rules are vegas_scripts_logic.js's.

import { STRINGS } from './strings.js';
import { newScripts, scriptText, SCRIPTS_BEFORE_NOTICE } from './vegas_scripts_logic.js';

const KNOWN_KEY = 'dodstudio.vegasScripts.knownIds';

/**
 * Returns `{ pointOut, rememberAll }` over `storage` (a localStorage-like
 * object). `pointOut(scripts)` toasts the scripts new since the last check
 * (a sticky toast, through `toast`, whose button calls `openWindow(ids)`),
 * then remembers every id in `scripts`. `rememberAll(scripts)` only
 * remembers them: the window lists every script, so none is new after it
 * opened. Storage that can't be read or written only costs the reminder.
 */
export function createVegasNewScriptNotice({ storage, toast, openWindow }) {
  const S = STRINGS.VEGAS_SCRIPTS;

  function readKnown() {
    try {
      const saved = JSON.parse(storage?.getItem(KNOWN_KEY) ?? 'null');
      return Array.isArray(saved) ? saved : SCRIPTS_BEFORE_NOTICE;
    } catch {
      return SCRIPTS_BEFORE_NOTICE;
    }
  }

  function rememberAll(scripts) {
    const ids = new Set([...readKnown(), ...(scripts || []).map((s) => s.id)]);
    try {
      storage?.setItem(KNOWN_KEY, JSON.stringify([...ids]));
    } catch {
      // Only the reminder: the script may be pointed out again next start.
    }
  }

  function pointOut(scripts) {
    const fresh = newScripts(scripts, readKnown());
    rememberAll(scripts);
    if (fresh.length === 0) return;
    const titles = fresh.map((s) => scriptText(s, S.SCRIPTS).title);
    // Sticky: shown once, so it waits for the user rather than fading while
    // they look elsewhere at start-up.
    toast(S.newScriptsNotice(titles), 'info', 0, {
      sticky: true,
      action: { label: S.NEW_SCRIPTS_ACTION, onClick: () => openWindow(fresh.map((s) => s.id)) },
    });
  }

  return { pointOut, rememberAll };
}
