// no_sound_take.js
// The Render tab's mark on a take with no sound (#2300): HLAE wrote it with
// the game's sound export off, so it has no sound.wav and renders with a
// silent track. The scan marks such a take (`has_no_sound` on each row); the
// row says so beside the take's name, in the partial-take mark's style, so
// the user knows the clip will be silent before rendering it.
import { STRINGS } from './strings.js';

/** The mark for a row, `{ label, title }`, or `null` for a take with sound. */
export function noSoundMark(job) {
  if (!job?.has_no_sound) return null;
  const R = STRINGS.RENDER;
  return { label: R.NO_SOUND_LABEL, title: R.NO_SOUND_TITLE };
}

/** Adds the mark after a name cell `fillNameCell` filled, when the take has
 *  no sound. */
export function appendNoSoundMark(cell, job) {
  if (!cell) return;
  const mark = noSoundMark(job);
  if (!mark) return;
  const chip = document.createElement('span');
  chip.className = 'rj-no-sound';
  chip.textContent = mark.label;
  chip.title = mark.title;
  cell.append(' ', chip);
}
