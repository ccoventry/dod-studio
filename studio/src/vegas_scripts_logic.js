// vegas_scripts_logic.js
// The rules of the Add Scripts to VEGAS… window (#2067, #1928), with no DOM:
// which scripts start ticked, which need the user, and what Install sends.
// The rows come from the backend's `vegas_scripts_status`
// (`native::vegas::menu`): `{ id, file_name, installed, old_copies }`, with
// `installed` one of the INSTALLED values.

/** How a script's copy in VEGAS's script menu compares with this Studio's. */
export const INSTALLED = Object.freeze({
  MISSING: 'missing',
  CURRENT: 'current',
  DIFFERENT: 'different',
});

/**
 * The ids ticked when the window opens: every copy that differs from this
 * version's (VEGAS keeps running it otherwise, #1928), and every script when
 * none is installed yet (a first install). A script the user left out before
 * stays unticked, and a current copy has nothing to do.
 */
export function defaultTicks(scripts) {
  const rows = scripts || [];
  const firstInstall = rows.every((s) => s.installed === INSTALLED.MISSING);
  return new Set(rows
    .filter((s) => firstInstall || s.installed === INSTALLED.DIFFERENT)
    .map((s) => s.id));
}

/** Whether a script's row asks something of the user: its copy differs from
 *  this version's, or an old copy sits beside it. */
export function needsAttention(script) {
  return script?.installed === INSTALLED.DIFFERENT || (script?.old_copies?.length ?? 0) > 0;
}

/** How many scripts need the user, for the mark on the Render tab's button. */
export function attentionCount(scripts) {
  return (scripts || []).filter(needsAttention).length;
}

/** The ticked ids, in the window's (the catalogue's) order: what Install
 *  sends. */
export function idsToInstall(scripts, ticks) {
  return (scripts || []).filter((s) => ticks.has(s.id)).map((s) => s.id);
}

/** The Select all box: 'all', 'some' (shown as a dash) or 'none'. */
export function selectAllState(scripts, ticks) {
  const n = idsToInstall(scripts, ticks).length;
  if (n === 0) return 'none';
  return n === (scripts || []).length ? 'all' : 'some';
}

/** The ticks after a click on Select all: all of them, unless all were. */
export function toggleAll(scripts, ticks) {
  return selectAllState(scripts, ticks) === 'all'
    ? new Set()
    : new Set((scripts || []).map((s) => s.id));
}

/** A script's title and description from the strings catalogue, by id; a
 *  script the catalogue has no text for shows its file name. */
export function scriptText(script, catalogue) {
  const text = catalogue?.[script.id];
  return {
    title: text?.title ?? script.file_name,
    description: text?.description ?? '',
  };
}
