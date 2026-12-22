// streak_range_tick.js
// Shift-click on a highlight's checkbox in Highlight Details (#2064): ticks
// or unticks the rows between it and the last one clicked, over the rows
// drawn now (range_select.js works out which).

import { createRangeSelect } from './range_select.js';
import { leftForHandTick } from './same_highlight_rows.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

const tickRange = createRangeSelect();

/**
 * `boxes` is the drawn rows' `{ streak, cb }` in order and `streak` the one
 * clicked; `same` is the same-highlight lookups and `afterChange()` runs
 * when other rows changed. The clicked row's own tick is its change event's,
 * right after. As Select All, a range ticks nothing that a Skip row (its box
 * is disabled) or a row left for a hand tick (#1584) stands for; unticking
 * clears them too, as Deselect All does.
 */
export function shiftTickStreaks(boxes, streak, e, { same, afterChange }) {
  const open = boxes.filter(({ cb }) => !cb.disabled);
  const picked = tickRange.pick(open.map((b) => b.streak), streak, e.shiftKey);
  if (picked.length < 2) return;
  const ticked = e.target.checked;
  const inRange = new Set(picked);
  let count = 1;
  open.forEach(({ streak: s, cb }) => {
    if (!inRange.has(s) || s === streak) return;
    if (ticked && leftForHandTick(same, s)) return;
    cb.checked = ticked;
    s.selected = ticked;
    count += 1;
  });
  // Every other row was left for a hand tick: nothing but the clicked row's
  // own tick changed, so there is no range to log.
  if (count === 1) return;
  logFrontendEvent(STRINGS.HIGHLIGHTS.rangeCheckLog(count, ticked));
  afterChange();
}
