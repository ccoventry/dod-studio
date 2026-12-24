// queue_part_warning.js
// Whether a queued demo's own row shows a warning, without drawing the row
// (#1646): a folded demo group counts its parts that do, so folding never
// hides one. The same conditions the row's badges and hints test, read
// from what the demo and the status caches already hold; nothing here
// starts a check or builds an element.

import { overPacketEntityLimit } from './packet_entity_limit.js';
import { hasNoCameraData } from './camera_data.js';
import { isMultiMapDemo } from './queue_multimap.js';
import { isDamagedDemo } from './repair_view.js';
import { isAlreadySplit, splitStatus } from './split_status.js';
import { offersRepair, repairableStatus } from './repair_status.js';

/**
 * True when `demo`'s row shows a warning: missing on disk, over the
 * engine's entity limit, no camera data, several maps not yet split, or
 * damaged with a repair still on offer (not repaired and split, and not
 * known to be beyond repair). `split` and `repairable` are the status
 * caches (split_status.js, repair_status.js), swappable for tests; only
 * their last known answers are read.
 */
export function partNeedsALook(demo, { split = splitStatus, repairable = repairableStatus } = {}) {
  if (demo.missing || overPacketEntityLimit(demo) || hasNoCameraData(demo)) return true;
  const alreadySplit = isAlreadySplit(split.last(demo.path));
  if (isMultiMapDemo(demo) && !alreadySplit) return true;
  return isDamagedDemo(demo) && !alreadySplit && offersRepair(demo, repairable.last(demo.path));
}
