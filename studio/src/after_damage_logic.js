// after_damage_logic.js
// The DOM-free half of the highlights after a demo's damage (#2299): what the
// warning above the list says of them, and which of them the list has already begun.

import { TRY } from './after_damage_tries.js';
import { damagedParts } from './detail_damage_warning_logic.js';
import { STRINGS } from './strings.js';

/**
 * What the warning says of a try's `answer` (after_damage_tries.js's `of`), or null for
 * nothing: `{ percent }` while it looks, or `{ count, shown, laterMaps }` once it found
 * the recording after the damage, `shown` of the `count` highlights being in the list
 * (`isVisible(streak)`, the Player filter) and `laterMaps` whether the recording goes on
 * to maps whose highlights aren't among them. Pure.
 */
export function afterDamageFacts(answer, isVisible = () => true) {
  switch (answer?.status) {
    case TRY.LOOKING: return { percent: Math.floor(Math.min(Math.max(answer.fraction || 0, 0), 1) * 100) };
    case TRY.FOUND: return { count: answer.streaks.length, shown: answer.streaks.filter(isVisible).length, laterMaps: answer.maps > 1 };
    default: return null;
  }
}

/** What is said where `demos` list no highlight. A damaged one was scanned up to the
 *  damage, and those after it can be listed right below. Pure. */
export function noHighlightsText(demos) {
  return damagedParts(demos).length ? STRINGS.HIGHLIGHTS.EMPTY_BEFORE_DAMAGE : STRINGS.HIGHLIGHTS.EMPTY_NO_STREAKS;
}

/** Whether the highlight's first kill is before the damage: the list above has it
 *  too, with the kills up to there. Pure. */
export function startsBefore(streak, damage) {
  const [first] = streak.viewdemo_times || [];
  return first !== undefined && first <= damage.read_up_to_secs;
}
