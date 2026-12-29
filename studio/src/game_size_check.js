// game_size_check.js
// Warns on a Width and Height the game doesn't have. The game says nothing: it
// captures 640x480 instead. Which sizes it has is taken from the ones the
// screen lists (native's sys::display_modes), so this only warns, at the field
// and above Start, and the batch itself stops at a first clip of another size
// (wrong_size_takes.rs).

import { STRINGS } from './strings.js';
import { numberField } from './number_field.js';
import { setFieldError, clearFieldError } from './field_error.js';
import { gameSizes } from './ipc_bridge.js';

const WIDTH = '#config-res-width';
/** How many of the game's sizes the warning names. */
const NAMED = 2;

/** The sizes the game has as `[width, height]`, or null until they are known. */
let known = null;

/** The `NAMED` sizes of `sizes` nearest to `width` x `height`, nearest first. */
export function nearestSizes(sizes, width, height) {
  const off = ([w, h]) => Math.abs(w - width) + Math.abs(h - height);
  return [...sizes].sort((a, b) => off(a) - off(b)).slice(0, NAMED);
}

/** What to say of this size, or '' when the game has it, when AGR mode records
 *  no picture, or when nothing is known of the game's sizes. */
export function gameSizeProblem({ captureMode, width, height }, sizes) {
  if (captureMode === 'agr' || !sizes?.length) return '';
  if (sizes.some(([w, h]) => w === width && h === height)) return '';
  const near = nearestSizes(sizes, width, height).map(([w, h]) => `${w}x${h}`);
  return STRINGS.CAPTURE_FIELDS.sizeNotInGame(`${width}x${height}`, near);
}

/** Marks or clears Width for the size in the fields now, and returns what the
 *  mark says. Reads the fields itself: a launch check that waited on a slow
 *  folder must not bring back the mark of a size changed since. */
export function syncGameSize() {
  const input = document.querySelector(WIDTH);
  if (!input) return '';
  const message = gameSizeProblem({
    captureMode: document.querySelector('#config-capture-mode')?.value,
    width: numberField(WIDTH, 1280, { integer: true, positive: true }),
    height: numberField('#config-res-height', 720, { integer: true, positive: true }),
  }, known);
  if (message) {
    setFieldError(input, message, { autoClear: false });
    input.dataset.gameSizeError = '1';
  } else if (input.dataset.gameSizeError) {
    clearFieldError(input);
    delete input.dataset.gameSizeError;
  }
  return message;
}

/** Asks for the game's sizes now, and again when the window comes back to the
 *  front: the screen may have been changed in Windows meanwhile. `onChange`
 *  runs when they are not the ones known. */
export function startGameSizeCheck(onChange) {
  const read = async () => {
    const sizes = await gameSizes().catch(() => null);
    if (!Array.isArray(sizes) || JSON.stringify(sizes) === JSON.stringify(known)) return;
    known = sizes;
    onChange();
  };
  window.addEventListener('focus', read);
  return read();
}
