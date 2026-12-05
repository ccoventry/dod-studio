// detail_damage_warning.js
// Highlight Details' warning for a damaged demo (#1668). A demo damaged
// partway is scanned only up to its first gap (#811), so highlights after it
// are missing from the list without a word. The warning sits above the list
// with the row's Repair (queue_repair_hint.js, #15) beside it; for a demo
// group it names each damaged part.
//
// A highlight's capture runs a post-roll past its last kill. When that window
// reaches the damage point the game stops mid-clip, so the warning also counts
// those highlights. It is a warning, not a clamp: the post-roll is the user's
// setting, and a repair makes the question moot.

import { isDamagedDemo } from './repair_view.js';
import { damagedRepairHint } from './queue_repair_hint.js';
import { highlightEndSeconds } from './highlight_time.js';
import { clockFloor } from './time_format.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

const R = STRINGS.REPAIR;

/** The damaged demos among `parts`, in order: `{ demo, clock }`, `clock` the
 *  damage point as m:ss on the playback clock. Pure. */
export function damagedParts(parts) {
  return (parts || [])
    .filter(isDamagedDemo)
    .map((demo) => ({ demo, clock: clockFloor(demo.damage.read_up_to_secs) }));
}

/** How many of a damaged demo's listed highlights end so close to the damage
 *  that `postRoll` seconds after the last kill reach it. A highlight without
 *  a playback clock (saved before viewdemo_times) is not counted. Pure. */
export function afterRollsHittingDamage(demo, postRoll) {
  if (!isDamagedDemo(demo) || !(postRoll > 0)) return 0;
  const damageAt = demo.damage.read_up_to_secs;
  return (demo.streaks || []).filter((streak) => {
    const end = highlightEndSeconds(streak);
    return end !== null && end + postRoll > damageAt;
  }).length;
}

/** The post-roll the Configuration tab holds, in seconds (0 when unset). */
function configuredPostRoll() {
  return parseFloat(document.querySelector('#config-post-roll')?.value) || 0;
}

/**
 * @param {object} deps  getHandlers() the row's `{ repair, repairSplit }`
 *   (queue_repair.js, via main.js); getPostRoll() the post-roll in seconds.
 * @returns {(parts: object[], { grouped: boolean }) => HTMLElement|null}
 *   the warning for the demos Highlight Details lists, or null when none is
 *   damaged. Each damaged demo gets its own line and Repair.
 */
export function createDetailDamageWarning({ getHandlers, getPostRoll = configuredPostRoll }) {
  return function damageWarning(parts, { grouped = false } = {}) {
    const damaged = damagedParts(parts);
    if (damaged.length === 0) return null;
    const box = document.createElement('div');
    box.className = 'detail-damage-warning';
    box.setAttribute('role', 'alert');
    const postRoll = getPostRoll();
    for (const { demo, clock } of damaged) {
      const line = document.createElement('div');
      line.className = 'detail-damage-line';
      const text = document.createElement('span');
      const part = demo.name || fileNameOf(demo.path || '');
      text.textContent = grouped ? R.detailPartDamaged(part, clock) : R.detailDamaged(clock);
      line.append(text);
      const hint = damagedRepairHint(demo, getHandlers(), { repairLabel: R.DETAIL_REPAIR_BUTTON });
      if (hint) line.append(hint);
      const near = afterRollsHittingDamage(demo, postRoll);
      if (near > 0) {
        const note = document.createElement('div');
        note.className = 'detail-damage-afterroll';
        note.textContent = R.detailAfterRoll(near, postRoll);
        line.append(note);
      }
      box.append(line);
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
