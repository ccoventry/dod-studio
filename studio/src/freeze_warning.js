// freeze_warning.js
// The game stopped drawing frames mid-batch (#2388): the hook DLL's watchdog
// sees no frame for its hang threshold (20 s by default) and tells Studio,
// which otherwise shows nothing in frame-sequence mode until someone looks.
// A warning line under the capture status line and one toast say so, and the
// line says when frames came back. A warning only: the batch waits, and
// Cancel Batch is the user's to press. The line stays after the batch ends,
// for someone back from an overnight batch, and goes at the next batch's
// start; a batch that ended with the game still frozen (OBS mode's stall
// stop, the game closed, Cancel) says so in the past tense, not that the
// batch is waiting.
//
// The hook stays quiet for a long load still loading textures (the first HD
// map, #1557), a debugger, the hang test, and the watchdog turned off
// (goldsrc-hooks hang/freeze_notice.rs); a held batch and a game behind other
// windows still draw frames.
//
// Fed by `capture_game_freeze` (capture_manager.rs: `{ frozen, seconds }`)
// and `capture_status`, for when a batch starts. The activity log's lines are
// written by the backend (native capture_engine/markers.rs).

import { STRINGS } from './strings.js';
import { onBatchStart } from './batch_start.js';

let started = false;

/** What a report does to the line: `{ text, toast, frozen, seconds }`, or
 *  null when it changes nothing (an end with no freeze shown, or a bad
 *  payload). `shownFrozen`: whether the line says the game is frozen now;
 *  `seconds`: the whole seconds the line shows. */
export function freezeLine(payload, shownFrozen) {
  const seconds = Number(payload?.seconds);
  if (typeof payload?.frozen !== 'boolean' || !Number.isFinite(seconds) || seconds < 0) return null;
  if (payload.frozen) {
    const whole = Math.floor(seconds);
    return { text: STRINGS.GAME_FREEZE.frozen(whole), toast: !shownFrozen, frozen: true, seconds: whole };
  }
  if (!shownFrozen) return null;
  const whole = Math.round(seconds);
  return { text: STRINGS.GAME_FREEZE.resumed(whole), toast: false, frozen: false, seconds: whole };
}

/** Listens for the reports and keeps `el` (the line) up to date. */
export function startFreezeWarning({ el, listen, toast = () => {} }) {
  // The capture pane's setup can run again; one set of listeners is enough.
  if (started) return;
  started = true;
  let shownFrozen = false;
  let shownSeconds = 0;

  onBatchStart(
    listen,
    () => {
      shownFrozen = false;
      if (el) {
        el.hidden = true;
        el.textContent = '';
      }
    },
    () => {
      // The batch ended with the game still frozen: no batch waits now.
      if (!shownFrozen) return;
      shownFrozen = false;
      if (el) el.textContent = STRINGS.GAME_FREEZE.endedFrozen(shownSeconds);
    },
  ).catch((err) => console.error('Failed to register the freeze warning status listener:', err));

  listen('capture_game_freeze', (event) => {
    const line = freezeLine(event.payload, shownFrozen);
    if (!line) return;
    shownFrozen = line.frozen;
    shownSeconds = line.seconds;
    if (line.toast) toast(line.text);
    if (!el) return;
    el.hidden = false;
    el.textContent = line.text;
    el.title = STRINGS.GAME_FREEZE.LINE_TITLE;
  }).catch((err) => console.error('Failed to register the freeze warning listener:', err));
}
