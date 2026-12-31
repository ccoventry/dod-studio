// game_size_check.js
// Warns on a Width and Height the game doesn't have. The game says nothing: it
// captures 640x480 instead. Which sizes it has is taken from the ones the
// screen lists (native's sys::display_modes), so this only warns, at the field
// and under Start, and the batch itself stops at a first clip of another size
// (wrong_size_takes.rs).

import { STRINGS } from './strings.js';
import { numberField } from './number_field.js';
import { markFieldInvalid } from './field_error.js';
import { gameSizes } from './ipc_bridge.js';

const FIELDS = ['#config-res-width', '#config-res-height'];
/** The line under both boxes, which has room for the message. */
const NOTE = '#config-game-size-note';
/** How many of the game's sizes the warning names. */
const NAMED = 2;
/** What the game captures at instead: no size to suggest. */
const FALLBACK = '640x480';
/** How far apart two shapes (width over height) may be and count as the same. */
const SAME_SHAPE = 0.01;

const named = ([w, h]) => `${w}x${h}`;

/** The sizes the game has as `[width, height]`, or null until they are known. */
let known = null;

/** The `NAMED` sizes of `sizes` to use instead of `width` x `height`: those of
 *  the same shape first, then the nearest. */
export function sizesInstead(sizes, width, height) {
  const reshaped = ([w, h]) => Math.abs((w * height) / (h * width) - 1) > SAME_SHAPE;
  const off = ([w, h]) => Math.abs(w - width) + Math.abs(h - height);
  return sizes.filter((size) => named(size) !== FALLBACK)
    .sort((a, b) => reshaped(a) - reshaped(b) || off(a) - off(b))
    .slice(0, NAMED);
}

/** What to say of this size, or '' when the game has it, when AGR mode records
 *  no picture, or when nothing is known of the game's sizes. */
export function gameSizeProblem({ captureMode, width, height }, sizes) {
  if (captureMode === 'agr' || !sizes?.length) return '';
  if (sizes.some(([w, h]) => w === width && h === height)) return '';
  return STRINGS.CAPTURE_FIELDS.sizeNotInGame(named([width, height]), sizesInstead(sizes, width, height).map(named));
}

/** Marks or clears both boxes for the size in them now, and returns what the
 *  line under them says. Reads the boxes itself: a launch check that waited on a
 *  slow folder must not bring back the mark of a size changed since. Says
 *  nothing while one of them is being typed in: "19" is on the way to 1920. */
export function syncGameSize() {
  const boxes = FIELDS.map((field) => document.querySelector(field));
  const note = document.querySelector(NOTE);
  if (!note || boxes.includes(null)) return '';
  const message = boxes.includes(document.activeElement) ? '' : gameSizeProblem({
    captureMode: document.querySelector('#config-capture-mode')?.value,
    width: numberField(FIELDS[0], 1280, { integer: true, positive: true }),
    height: numberField(FIELDS[1], 720, { integer: true, positive: true }),
  }, known);
  boxes.forEach((box) => markFieldInvalid(box, message !== ''));
  if (note.textContent !== message) note.textContent = message;
  note.hidden = !message;
  return message;
}

/** Asks for the game's sizes now, and again when the window comes back to the
 *  front: the screen may have been changed in Windows meanwhile. `onChange`
 *  runs when they are not the ones known, and once a box is left. */
export function startGameSizeCheck(onChange) {
  const read = async () => {
    const sizes = await gameSizes().catch(() => null);
    if (!Array.isArray(sizes) || JSON.stringify(sizes) === JSON.stringify(known)) return;
    known = sizes;
    onChange();
  };
  window.addEventListener('focus', read);
  // After the focus has moved: from Width to Height nothing is said yet.
  FIELDS.forEach((field) => document.querySelector(field)?.addEventListener('focusout', () => setTimeout(onChange, 0)));
  return read();
}
