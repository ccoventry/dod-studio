// missing_wads_logic.js
// The pure half of the missing-WAD checks (#1592): grouping what the backend
// found, the line Review shows for the demos it leaves out, the progress
// line, and reading the WAD out of the game's Fatal Error box.

import { STRINGS } from './strings.js';
import { bytesText } from './download_progress.js';
import { fileNameOf } from './path_display.js';

/** Each WAD once, whatever its case, in the order first named: what one
 *  click gets. `found` is `demo_missing_wads`' answer. */
export function wadsOf(found) {
  const seen = new Map();
  for (const demo of Array.isArray(found) ? found : []) {
    for (const wad of demo.wads || []) {
      if (!seen.has(wad.toLowerCase())) seen.set(wad.toLowerCase(), wad);
    }
  }
  return [...seen.values()];
}

/** One entry per map: `[{ map, wads, demos: [names] }]`, maps in the order
 *  first seen, each demo once. */
export function groupByMap(found) {
  const byMap = new Map();
  for (const demo of Array.isArray(found) ? found : []) {
    if (!byMap.has(demo.mapName)) byMap.set(demo.mapName, { map: demo.mapName, wads: demo.wads || [], demos: [] });
    const entry = byMap.get(demo.mapName);
    if (!entry.demos.includes(demo.demoName)) entry.demos.push(demo.demoName);
  }
  return [...byMap.values()];
}

/** The line Review shows and logs for the demos it leaves out; null when
 *  it leaves none out. */
export function reviewLeftOutLine(found) {
  const demos = Array.isArray(found) ? found : [];
  if (demos.length === 0) return null;
  if (demos.length === 1) {
    const [d] = demos;
    return STRINGS.MAP_WADS.reviewLeftOut(d.demoName, d.mapName, d.wads);
  }
  return STRINGS.MAP_WADS.reviewLeftOutMany({
    count: demos.length,
    wads: wadsOf(demos),
    maps: groupByMap(demos).map((m) => m.map),
    // Each file name once: two demos of one name in different folders.
    demos: [...new Set(demos.map((d) => d.demoName))],
  });
}

/** The step line for one `wad_download_progress` event, or for the WAD
 *  `wad` (`index` of `count`) before its first event. */
export function wadProgressLine(wad, index, count, event) {
  const bytes = event?.done ? bytesText(event.done, event.total) : null;
  return STRINGS.MAP_WADS.gettingLine(event?.wad || wad, event?.index || index, event?.count || count, bytes);
}

/** The WAD a game error box names ("WARNING: couldn't open anjou2.wad"),
 *  or null for any other box. */
export function wadFromErrorText(text) {
  const match = /couldn't open\s+([^\s"']+\.wad)\b/i.exec(String(text || ''));
  if (!match) return null;
  // The engine names the bare file, but take the name after any folder.
  return fileNameOf(match[1]);
}

/** The WADs of `wads` whose result in `results` (`fetch_missing_wads`' answer)
 *  is a failure, or that have no result at all. */
export function stillMissing(wads, results) {
  const ok = new Set((Array.isArray(results) ? results : [])
    .filter((r) => r && !r.error && r.source)
    .map((r) => String(r.name).toLowerCase()));
  return wads.filter((w) => !ok.has(w.toLowerCase()));
}
