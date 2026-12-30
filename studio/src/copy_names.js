// copy_names.js
// How a message names a demo and the copies of it that stay (queue_covered_demos.js,
// copy_switch.js).

import { fileNameOf, folderOf, shortFolder } from './path_display.js';

/** How long a message that names demos stays up. */
export const NAMES_TOAST_MS = 12000;

/** `demo`'s and its keepers' names for a message: file names, with the
 *  folder added when a copy has the same name. */
export function namesFor({ demo, keepers }) {
  const own = fileNameOf(demo.path);
  const clash = keepers.some((k) => fileNameOf(k.path).toLowerCase() === own.toLowerCase());
  const name = (d) => (clash ? `${fileNameOf(d.path)} (${shortFolder(folderOf(d.path))})` : fileNameOf(d.path));
  return { name: name(demo), keepers: keepers.map(name) };
}
