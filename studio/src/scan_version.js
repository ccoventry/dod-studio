// scan_version.js
// Which queued demos an older DoD Studio scanned. Each scan stamps a demo
// with `highlights_version`, the version of highlight detection that listed
// its highlights (`analysis::highlights::HIGHLIGHTS_VERSION`; a Rust test
// checks this copy agrees). A demo without it, or without a field a newer
// scan adds, is out of date: the queue scan parses it again instead of
// skipping it as unchanged, and opening a project offers to rescan it
// (project_rescan.js).

import { demoHasTeams } from './project_teams.js';
import { directoryUnknown } from './repair_view.js';

export const HIGHLIGHTS_VERSION = 7;

/**
 * True when `demo` was scanned by this version of highlight detection and
 * has every field a scan now fills: file_key, map_name (#441), teams (#445),
 * signon_maps (#217), no_camera_data (#920), damage (#15), and per highlight `spectated`
 * (#247), `viewdemo_times` (#434), `headshots` (#1128), `flag_tags`
 * (#1132), `shots` (with each one's `turn`) and `through` (#621). `lost_directory` (#2059) only where it matters
 * (`directoryUnknown`).
 * Not `file_tail` (#1972): it says nothing about the highlights, and a scan
 * that skips the demo as unchanged fills it in (demo_identity.js).
 * `stall_stop_secs` (#2297) is left out: about one demo in 400 has one, and a
 * rescan of every project is too much to ask for the offer to repair it. A demo
 * gets it with its next scan.
 */
export function scanIsCurrent(demo) {
  if (!demo) return false;
  return Boolean(demo.file_key)
    && demo.map_name !== undefined
    && demoHasTeams(demo)
    && demo.signon_maps !== undefined
    && demo.no_camera_data !== undefined
    && demo.damage !== undefined
    && !directoryUnknown(demo)
    && (demo.highlights_version ?? 0) >= HIGHLIGHTS_VERSION
    && (demo.streaks || []).every((s) => s.spectated !== undefined && s.viewdemo_times !== undefined && s.headshots !== undefined
      && s.flag_tags !== undefined && shotsAreCurrent(s.shots) && s.through !== undefined);
}

/** Whether a highlight's `shots` hold all a scan now says of a shot: `turn`
 *  came after the rest. `null` is a kill the demo's recorder didn't make. */
function shotsAreCurrent(shots) {
  return Array.isArray(shots) && shots.every((shot) => !shot || shot.turn !== undefined);
}

/** The demos a rescan would bring up to date; a missing file can't be read. */
export function outdatedDemos(demos) {
  return (demos || []).filter((d) => !d.missing && !scanIsCurrent(d));
}
