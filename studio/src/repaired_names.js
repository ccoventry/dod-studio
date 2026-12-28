// repaired_names.js
// The names Studio gives a repaired copy of a demo (hl_demo_auditor's
// `repaired_path`): `<stem>_repaired`, `<stem>_repaired-<n>` when that is
// taken, and Split Maps' names for its pieces. Nothing in the file says that a
// demo was repaired, so its name is all there is to tell it by. Pure.

import { fileNameOf } from './path_display.js';

/** What a later repair adds to `_repaired`: 2 to 1000 with no leading zero
 *  (hl_demo_auditor's `repair_number`). */
const LATER_REPAIR = '-(?:[2-9]|[1-9]\\d{1,2}|1000)';
const LATER_REPAIRS_PIECE = new RegExp(`_repaired${LATER_REPAIR}(?=_split)`, 'i');
const REPAIRED = new RegExp(`_repaired(?:${LATER_REPAIR})?(?:_.+)?(?: \\(\\d+\\))?$`);

/** The file name without its folder and `.dem`, lower case. */
export function fileStem(path) {
  return fileNameOf(path).replace(/\.dem$/i, '').toLowerCase();
}

/** A piece's `stem` with the number of a later repair taken out, `_repaired-2`
 *  read as `_repaired`. */
export function withoutRepairNumber(stem) {
  return stem.replace(LATER_REPAIRS_PIECE, '_repaired');
}

/** The file stem of the demo that the one at `path` is a repaired copy of, or
 *  a Split Maps piece of a repaired copy; null for any other demo. */
export function repairedFrom(path) {
  const stem = fileStem(path);
  return REPAIRED.test(stem) ? stem.replace(REPAIRED, '') : null;
}
