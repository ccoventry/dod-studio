// detail_damage_warning.js
// Highlight Details' warning for a damaged demo (#1668). A demo damaged
// partway is scanned only up to its first gap (#811), so highlights after it
// are missing from the list without a word. The warning sits above the list
// with the row's Repair (queue_repair_hint.js, #15) beside it; for a demo
// group it names each damaged part.
//
// A highlight's capture runs Stop Trail + Post-roll past its last kill. When
// that window reaches the damage point the game stops mid-clip, so the
// warning also counts those highlights. It is a warning, not a clamp: both
// are the user's settings, and a repair makes the question moot. What the
// game does at that point is not measured (docs/ has no answer yet), so the
// note says "can".
//
// The text follows what the Repair buttons offer: a demo whose damage the
// repair cannot cut out, or whose repair is already split next to it, is not
// told to repair. Until the repair check answers it says nothing of Repair,
// and once a repair of the demo was tried it says what that came to in
// place of the offer (#1974): a repair can end at a break past which the
// rest of the recording could not be read, or fail, and only trying finds
// that out. A repair of the demo can run from the Analyzer, the game's
// damaged-demo notice or the Damaged Demos tab too: when any ends, the lines
// on show say what it came to in place, without a redraw of the list, which
// would take the caret out of a note being typed. A Repair & Split's split
// ends after its repair: the demo's line is then built anew, so its hint asks
// again whether the repair is split.

import { repairableStatus } from './repair_status.js';
import { damagedRepairHint, repairJobFor } from './queue_repair_hint.js';
import { damagedParts, afterRollsHittingDamage, captureTail, secondsText, tellsToRepairFirst } from './detail_damage_warning_logic.js';
import { numberField } from './number_field.js';
import { fileNameOf, samePath } from './path_display.js';
import { splitStatus } from './split_status.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;

/** The Configuration tab's Stop Trail and Post-roll, read the way a capture
 *  batch reads them (capture_pane.js batchSettingsPayload). */
function configuredTail() {
  return captureTail(numberField('#config-record-stop-trail', 5.0), numberField('#config-post-roll', 1.0));
}

/** Sets `el`'s text when it differs: the warning is a live region, which a
 *  screen reader reads out again on every write. */
function setText(el, text) {
  if (el.textContent !== text) el.textContent = text;
}

/**
 * @param {object} deps  getHandlers() the row's `{ repair, repairSplit }`
 *   (queue_repair.js, via main.js); getTail() the seconds a capture runs past
 *   its last kill; redraw() redraws Highlight Details, called when Stop Trail
 *   or Post-roll changes so the count follows.
 * @returns {(parts: object[], options) => HTMLElement|null}
 *   the warning for the demos Highlight Details lists, or null when none is
 *   damaged. `options`: `numbers`/`count` (a group's part numbers and size,
 *   for "Part 2/3"), `isVisible(demo, streak)` (the list's Player filter).
 *   Each damaged demo gets its own line and Repair.
 */
export function createDetailDamageWarning({ getHandlers, getTail = configuredTail, redraw = () => {} }) {
  document.addEventListener('input', (e) => {
    if (!e.target?.matches?.('#config-post-roll, #config-record-stop-trail')) return;
    // Only a pane that shows the warning has a count to update; any other
    // demo's pane is left as it is (no rebuild per key press).
    if (document.querySelector('.detail-damage-warning')) redraw();
  });
  // The lines of the warning on show: `{ demo, el, hint, build }`.
  let shown = [];
  repairableStatus.onTried(() => shown.forEach(({ hint }) => hint?.refresh()));
  const renew = (path) => shown.filter((line) => samePath(line.demo.path, path)).forEach((line) => {
    const old = line.el;
    Object.assign(line, line.build());
    old.replaceWith(line.el);
  });
  splitStatus.onForgotten((path) => {
    // A hint built while the demo's own job runs shows its bar and doesn't
    // ask whether it is split, so a split run from a row or this pane waits
    // for that job's end.
    const job = repairJobFor(path);
    if (!job) renew(path);
    else job.promise.catch(() => {}).then(() => renew(path)); // a failed job is logged and reported where it runs
  });

  /** One damaged demo's line and its Repair hint, `{ el, hint }`: `clock`
   *  where it breaks, `part` its `{ number, count }` in a group or null,
   *  `near` its highlights within `tail` seconds of the damage. */
  function damageLine(demo, { clock, part, near, tail }) {
    const line = document.createElement('div');
    line.className = 'detail-damage-line';
    const text = document.createElement('span');
    line.append(text);
    const note = document.createElement('div');
    note.className = 'detail-damage-afterroll';
    // Both texts follow the hint's answer (its check runs when it is built).
    const say = (offer, tried = null, missingEnd = false) => {
      const name = demo.name || fileNameOf(demo.path || '');
      const damaged = part
        ? R.detailPartDamaged({ ...part, name }, clock, offer, tried)
        : R.detailDamaged(clock, offer, tried);
      setText(text, damaged + (missingEnd ? R.MISSING_END : ''));
      setText(note, near > 0 ? R.detailAfterRoll(near, secondsText(tail), tellsToRepairFirst(offer, tried)) : '');
    };
    say('checking');
    const hint = damagedRepairHint(demo, getHandlers(), { repairLabel: R.DETAIL_REPAIR_BUTTON, onOffer: say });
    if (hint) line.append(hint);
    else say('none');
    if (near > 0) line.append(note);
    return { el: line, hint };
  }

  return function damageWarning(parts, { numbers = null, count = 0, isVisible = () => true } = {}) {
    const damaged = damagedParts(parts);
    shown = [];
    if (damaged.length === 0) return null;
    const box = document.createElement('div');
    box.className = 'detail-damage-warning';
    box.setAttribute('role', 'status');
    const tail = getTail();
    for (const { demo, index, clock } of damaged) {
      const near = afterRollsHittingDamage(demo, tail, (streak) => isVisible(demo, streak));
      const part = numbers ? { number: numbers[index], count } : null;
      const build = () => damageLine(demo, { clock, part, near, tail });
      const line = { demo, build, ...build() };
      shown.push(line);
      box.append(line.el);
    }
    return box;
  };
}

let installed = () => null;

/** Installs the builder `createDetailDamageWarning` made (main.js); without
 *  one, Highlight Details shows no warning. */
export function setDetailDamageWarning(warning) {
  installed = warning;
}

/** The warning for the demos Highlight Details lists, or null. */
export function detailDamageWarning(parts, options) {
  return installed(parts, options);
}
