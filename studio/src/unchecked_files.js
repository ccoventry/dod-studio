// unchecked_files.js
// What a Demo Auditor search says of the files it could say nothing about:
// those that couldn't be read, those named .dem with no demo in them (a copy
// that failed), and those whose start isn't a demo's. Without it a search that read none of a folder's demos
// ended as if they were all fine.
//
// Pure.

import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** Names shown before "and N more". */
const NAMES_SHOWN = 3;

function namesText(names) {
  const more = names.length - NAMES_SHOWN;
  return names.slice(0, NAMES_SHOWN).join(', ') + (more > 0 ? STRINGS.UNCHECKED_FILES.more(more) : '');
}

/** The sentence for `unread` (`[{ path, error }]`), or '' for none. */
export function unreadSentence(unread) {
  if (!unread?.length) return '';
  return STRINGS.UNCHECKED_FILES.unread(unread.length, namesText(unread.map((d) => `${fileNameOf(d.path)} (${d.error})`)));
}

/** The sentence for the files at `empty`, or '' for none. */
export function emptySentence(empty) {
  return empty?.length ? STRINGS.UNCHECKED_FILES.empty(empty.length, namesText(empty.map(fileNameOf))) : '';
}

/** The sentence for the files at `badStart`, or '' for none. */
export function badStartSentence(badStart) {
  return badStart?.length ? STRINGS.UNCHECKED_FILES.badStart(badStart.length, namesText(badStart.map(fileNameOf))) : '';
}

/** `line` with every sentence that isn't '' after it. */
export function withSentences(line, ...sentences) {
  return [line, ...sentences].filter(Boolean).join(' ');
}
