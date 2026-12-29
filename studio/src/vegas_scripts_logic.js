// vegas_scripts_logic.js
// The rules of the Add Scripts to VEGAS… window (#2067, #1928), with no DOM:
// which scripts start ticked, which are new, which need the user, and what
// Install sends.
// The rows come from the backend's `vegas_scripts_status`
// (`native::vegas::menu`): `{ id, file_name, installed, old_copies }`, with
// `installed` one of the INSTALLED values.

/** How a script's copy in VEGAS's script menu compares with this Studio's. */
export const INSTALLED = Object.freeze({
  MISSING: 'missing',
  CURRENT: 'current',
  DIFFERENT: 'different',
  // Online-only on a cloud drive, so not read (native's `Installed::InCloud`).
  IN_CLOUD: 'in_cloud',
});

/** Whether a script has a copy under an earlier name beside it. */
const hasOldCopy = (script) => (script?.old_copies?.length ?? 0) > 0;

/** Whether a script is in VEGAS's script menu, under its name now or an
 *  earlier one (an online-only copy counts). */
export const isInMenu = (script) => script?.installed !== INSTALLED.MISSING || hasOldCopy(script);

/**
 * The ids ticked when the window opens: every copy that differs from this
 * version's (VEGAS keeps running it otherwise, #1928), every script not
 * installed under its name now but there under an earlier one (a rename,
 * so the user gets the new one in its place), and every script when none is
 * there under any name (a first install). A script the user left out before
 * stays unticked, and a current or online-only copy has nothing to do.
 */
export function defaultTicks(scripts) {
  const rows = scripts || [];
  const firstInstall = !hasStudioScripts(rows);
  return new Set(rows
    .filter((s) => firstInstall
      || s.installed === INSTALLED.DIFFERENT
      || (s.installed === INSTALLED.MISSING && hasOldCopy(s)))
    .map((s) => s.id));
}

/**
 * The scripts Studio shipped before it marked new ones: every release
 * that shipped a script (v0.2.1 on) shipped both, so someone who has
 * Studio's scripts from a release has seen both. The ids known when nothing
 * is stored yet.
 */
export const SCRIPTS_BEFORE_NEW_MARK = Object.freeze(['nameplates', 'relink_clips']);

/** Whether any of Studio's scripts is in VEGAS's script menu. */
export function hasStudioScripts(scripts) {
  return (scripts || []).some(isInMenu);
}

/**
 * The scripts to mark New after an update: ones this Studio ships that are
 * in the menu under no name and whose id isn't in `knownIds` (the ids the
 * user was already shown), and only for someone who has Studio's scripts.
 * Once any is installed the window ticks nothing new by itself (defaultTicks),
 * and not everyone reads the release notes.
 */
export function newScripts(scripts, knownIds) {
  const rows = scripts || [];
  if (!hasStudioScripts(rows)) return [];
  const known = new Set(knownIds || []);
  return rows.filter((s) => !isInMenu(s) && !known.has(s.id));
}

/** Whether a script's row asks something of the user: its copy differs from
 *  this version's, or an old copy sits beside it. */
export function needsAttention(script) {
  return script?.installed === INSTALLED.DIFFERENT || hasOldCopy(script);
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
