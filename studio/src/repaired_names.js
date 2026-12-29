// repaired_names.js
// The names Studio gives a repaired copy of a demo (hl_demo_auditor's
// `repaired_path`): `<stem>_repaired`, `<stem>_repaired-<n>` when that is
// taken, and Split Maps' names for its pieces. Nothing in the file says that a
// demo was repaired, so its name is all there is to tell it by. Pure.

import { fileNameOf, folderOf, pathKey } from './path_display.js';

/** What a later repair adds to `_repaired`: 2 to 1000 with no leading zero
 *  (hl_demo_auditor's `repair_number`). */
const LATER_REPAIR = '-(?:[2-9]|[1-9]\\d{1,2}|1000)';
const LATER_REPAIRS_PIECE = new RegExp(`_repaired${LATER_REPAIR}(?=_split)`, 'i');
/** What Split Maps adds to a demo's name, today's and the older names. */
const PIECE_SUFFIX = /^_(split\d+|dod)_/;
const REPAIRED = new RegExp(`_repaired(?:${LATER_REPAIR})?(?:_.+)?(?: \\(\\d+\\))?$`);

/** The file name without its folder and `.dem`, lower case. */
export function fileStem(path) {
  return fileNameOf(path).replace(/\.dem$/i, '').toLowerCase();
}

/** Whether the demo at `path` is named as a Split Maps piece of the one at `original`, or
 *  a repaired piece, wherever the two are. */
export function isNamedPieceOf(path, original) {
  const [stem, whole] = [path, original].map(fileStem);
  return stem.startsWith(whole) && PIECE_SUFFIX.test(stem.slice(whole.length));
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

/** Whether the demo at `path` is a repaired copy of the one at `original`, a
 *  piece of such a copy, or a repaired piece of it. Repair and Split Maps both
 *  write beside the demo they read, so one of that name in another folder is
 *  another file: the whole demo a stick's copy was taken from has its name. */
export function isRepairOf(path, original) {
  const source = repairedFrom(path);
  const stem = fileStem(original);
  return source !== null && (source === stem || (source.startsWith(stem) && PIECE_SUFFIX.test(source.slice(stem.length))))
    && pathKey(folderOf(path)) === pathKey(folderOf(original));
}
