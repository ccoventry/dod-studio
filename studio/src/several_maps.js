// several_maps.js
// A demo that recorded more than one map (#217): the analysis covers only the
// first. What Studio's notice (analyzer_multimap.js), the web analyzer's
// (web-analyzer/www) and the app's text need to know of it. The web analyzer
// bundles this file, so it stays free of Tauri.

/** The maps a report's demo recorded, when there is more than one; else null.
 *  An older cache entry has no `signon_maps` and shows nothing. */
export function multiMapList(report) {
  const maps = report?.state?.signon_maps || [];
  return maps.length > 1 ? maps : null;
}

/** How many enemy kills the analysed first map of `report` holds, from its
 *  players' highlights (`kill_streaks`: teamkills and world kills aren't in
 *  them). Null when the report has no player list to count. */
export function firstMapKills(report) {
  const players = report?.state?.players;
  if (!Array.isArray(players)) return null;
  return players.reduce((sum, p) => sum + (p.kill_streaks || []).reduce((n, s) => n + (s.kills || []).length, 0), 0);
}

/** The recorded maps as a text names them: "dod_anzio, dod_flash", or the
 *  name once for one map loaded again and again: "dod_anzio each time". */
export function mapNames(maps) {
  const again = maps.length > 1 && maps.every((map) => map === maps[0]);
  return again ? `${maps[0]} each time` : maps.join(', ');
}
