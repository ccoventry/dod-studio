// copy_names.js
// How a message names a demo and the copies of it that stay (queue_covered_demos.js,
// copy_switch.js).

import { namesApart } from './path_display.js';

/** How long a message that names demos stays up. */
export const NAMES_TOAST_MS = 12000;

/** `demo`'s and its keepers' names for a message (namesApart). */
export function namesFor({ demo, keepers }) {
  const [name, ...keeperNames] = namesApart([demo, ...keepers].map((d) => d.path));
  return { name, keepers: keeperNames };
}
