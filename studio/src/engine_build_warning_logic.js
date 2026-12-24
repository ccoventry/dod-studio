// engine_build_warning_logic.js
// The words and the once-per-install rule for engine_build_warning.js: an
// install whose engine DLLs aren't builds the hook DLL was checked against
// (native::sys::engine_build). No DOM, so Vitest covers it.

import { STRINGS } from './strings.js';

/** The warning for a `check_engine_build` result, or null when there is
 *  nothing to warn about (a supported or unreadable install, or no result).
 *  A feature id the catalog doesn't know is left out rather than shown raw. */
export function unsupportedBuildText(check) {
  if (check?.status !== 'unsupported') return null;
  const words = STRINGS.ENGINE_BUILD;
  const features = (check.features || [])
    .map((id) => words.FEATURES[id])
    .filter(Boolean);
  return words.unsupported(words.which(check.exe_build, check.differing || []), features);
}

/** An install's key: its hl.exe path compared the way Windows does (any
 *  case, either slash). */
export function installKey(gamePath) {
  return (gamePath || '').trim().replace(/\//g, '\\').toLowerCase();
}

/** A set of installs already warned about: `first(gamePath)` is true the
 *  first time it sees an install and false after, and false for no path. */
export function createOncePerInstall() {
  const seen = new Set();
  return {
    first(gamePath) {
      const key = installKey(gamePath);
      if (!key || seen.has(key)) return false;
      seen.add(key);
      return true;
    },
  };
}
