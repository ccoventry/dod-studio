// demos_crashed_maps.js
// Which of the queue's demos are on a map the game crashed on before (#207), for
// the chip on their cards (demo_card.js). The backend remembers those crashes;
// Start Capture Batch asks about the same ones (crash_map_warnings.js).

import { crashMapWarnings } from './ipc_bridge.js';
import { groupByMap } from './crash_map_warnings.js';
import { STRINGS } from './strings.js';

const keyOf = (demo) => String(demo.map_name || '').trim().toLowerCase();

/**
 * @param {object} app  redraw() draws the list again, for an answer that changed
 *   it; `ask` stands in for the backend in tests.
 * @returns {{ look: Function, chipFor: Function }}
 *   look(demos, { again }) asks about the maps not asked about yet, or about
 *   every one; chipFor(demo) gives `{ text, title }` or null.
 */
export function createCrashedMaps({ redraw, ask = crashMapWarnings }) {
  let asked = new Set();
  // Each crashed map's chip, by its name in lower case.
  const chips = new Map();

  /** Takes up the answers, a line per cause; true when a chip changed. */
  function takeUp(entries) {
    const lines = new Map();
    entries.forEach((entry) => {
      const seen = STRINGS.CRASH_MAPS.seen(entry.count, new Date(entry.lastUnixSecs * 1000).toLocaleDateString(), entry.build);
      const key = entry.map.toLowerCase();
      lines.set(key, [...(lines.get(key) ?? []), STRINGS.DEMOS_PAGE.crashedMapTitle(entry.map, entry.cause, seen)]);
    });
    let changed = false;
    lines.forEach((causes, key) => {
      const title = causes.join('\n');
      if (chips.get(key)?.title === title) return;
      chips.set(key, { text: STRINGS.DEMOS_PAGE.CRASHED_MAP, title });
      changed = true;
    });
    return changed;
  }

  async function look(demos, { again = false } = {}) {
    if (again) asked = new Set();
    // One demo stands for its map: only the map decides. A missing one can't be read.
    const paths = [];
    demos.forEach((demo) => {
      const key = keyOf(demo);
      if (!key || demo.missing || asked.has(key)) return;
      asked.add(key);
      paths.push(demo.path);
    });
    if (!paths.length) return;
    let warnings;
    try {
      warnings = await ask(paths);
    } catch {
      return; // ipc_bridge has logged it; a list with no chip is today's.
    }
    if (takeUp(groupByMap(warnings))) redraw();
  }

  return { look, chipFor: (demo) => chips.get(keyOf(demo)) ?? null };
}
