// queue_attention_logic.js
// What the Master Demo Queue's "needs attention" panel lists (#2065), apart
// from the maps (map_warnings.js keeps those): the demos with two maps in
// one file, damaged ones, ones with no camera data, and the sets that may be
// one half of a match. The conditions are the queue rows' own
// (queue_multimap.js, queue_repair_hint.js, camera_data.js), read from the
// status caches' last answers; nothing here asks the backend or builds an
// element.

import { isMultiMapDemo } from './queue_multimap.js';
import { isDamagedDemo } from './repair_view.js';
import { hasNoCameraData } from './camera_data.js';
import { isAlreadySplit } from './split_status.js';
import { offersRepair } from './repair_status.js';
import { setId } from './demo_groups_logic.js';

export const KIND = { GROUP: 'group', SPLIT: 'split', REPAIR: 'repair', CAMERA: 'camera' };

/** The window's sections after Maps needed, in the order they list. */
const SECTION_ORDER = [KIND.SPLIT, KIND.REPAIR, KIND.GROUP, KIND.CAMERA];

/**
 * The panel's rows, group offers first, then each demo's in queue order:
 * `{ id, kind, demos, set? }`. `offers` are demo_groups.js's sets still to
 * ask about; `dismissed` the ids hidden in this window (a group offer is
 * dismissed through demo_groups.js, so it is never filtered here). `split`
 * and `repairable` are the status caches (split_status.js, repair_status.js):
 * only their last answers are read.
 */
export function attentionItems({ demos, offers, dismissed, split, repairable }) {
  const items = offers.map((set) => ({ id: `${KIND.GROUP}|${setId(set.keys)}`, kind: KIND.GROUP, demos: set.demos, set }));
  for (const demo of demos) {
    if (demo.missing) continue;
    const found = [];
    const alreadySplit = isAlreadySplit(split.last(demo.path));
    const damaged = isDamagedDemo(demo);
    // A damaged demo's Split is held until its repair (Repair & Split is on
    // the repair row), as on its queue row.
    if (isMultiMapDemo(demo) && !alreadySplit && !damaged) found.push(KIND.SPLIT);
    if (damaged && !alreadySplit && offersRepair(demo, repairable.last(demo.path))) found.push(KIND.REPAIR);
    if (hasNoCameraData(demo)) found.push(KIND.CAMERA);
    for (const kind of found) {
      const id = `${kind}|${demo.path}`;
      if (!dismissed.has(id)) items.push({ id, kind, demos: [demo] });
    }
  }
  return items;
}

/** How many rows of each kind: for the activity log, never the list. */
export function countByKind(items) {
  const counts = {};
  for (const item of items) counts[item.kind] = (counts[item.kind] || 0) + 1;
  return counts;
}

/** One text that changes when the panel's rows do. */
export function signature(items) {
  return items.map((i) => i.id).join('\n');
}

/** The rows of each kind, as `{ kind, items }` in SECTION_ORDER, empty kinds left out. */
export function sectionsOf(items) {
  return SECTION_ORDER.map((kind) => ({ kind, items: items.filter((i) => i.kind === kind) })).filter((s) => s.items.length > 0);
}

/**
 * What the bar says: how many different demos need something, and how many
 * rows of each kind (`maps` the map problems still shown, which carry the
 * paths of the demos they are about).
 */
export function barCounts(items, mapProblems) {
  const paths = new Set();
  items.forEach((i) => i.demos.forEach((d) => paths.add(d.path)));
  mapProblems.forEach((p) => (p.demoPaths || []).forEach((path) => paths.add(path)));
  const counts = { maps: mapProblems.length, ...countByKind(items) };
  const total = mapProblems.length + items.length;
  return { demos: paths.size, counts: { maps: 0, split: 0, repair: 0, group: 0, camera: 0, ...counts }, total };
}
