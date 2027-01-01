// detail_damage_warning_logic.js
// The DOM-free half of Highlight Details' damaged-demo warning (#1668): which
// demos are damaged, and which highlights' capture would run into the damage.

import { isDamagedDemo } from './repair_view.js';
import { isMultiMapDemo } from './queue_multimap.js';
import { highlightEndSeconds } from './highlight_time.js';
import { clockFloor } from './time_format.js';

/** The damaged demos among `parts`, in order: `{ demo, index, clock, map }`,
 *  `index` the demo's place in `parts`, `clock` the damage point as m:ss on
 *  the playback clock, which starts over with each map: `map` is the one it is
 *  in, `{ name, number }`, for a demo of several, else null. Pure. */
export function damagedParts(parts) {
  return (parts || [])
    .map((demo, index) => ({ demo, index }))
    .filter(({ demo }) => isDamagedDemo(demo))
    .map(({ demo, index }) => ({ demo, index, clock: clockFloor(demo.damage.read_up_to_secs), map: damagedMap(demo) }));
}

/** A demo is read up to its damage, so that is in the last map found in it. */
const damagedMap = (demo) => (isMultiMapDemo(demo)
  ? { name: demo.signon_maps.at(-1), number: demo.signon_maps.length } : null);

/** Whether the warning's after-roll note tells the user to repair first, for
 *  what the Repair buttons offer (queue_repair_hint.js's `onOffer`): a repair
 *  offered for a gap, which may bring back what comes after it. Not for a
 *  file cut off before its end (#1983): its repair ends at the same cut. Not
 *  while the repair check has not answered, nor once a repair was tried
 *  (`tried`, #1974): the line says what it came to instead. Pure. */
export function tellsToRepairFirst(offer, tried = null) {
  return offer === 'offered' && !tried;
}

/** Seconds a highlight's capture runs past its last kill: Stop Trail (the
 *  recording's tail) plus Post-roll (the game's wait before moving on), the
 *  sum native's patch builder adds to a clip's end. Pure. */
export function captureTail(stopTrail, postRoll) {
  const sum = (Number(stopTrail) || 0) + (Number(postRoll) || 0);
  return sum > 0 ? sum : 0;
}

/** How many of a damaged demo's highlights end so close to the damage that
 *  `tail` seconds after the last kill reach it. `isVisible(streak)` limits
 *  the count to the highlights the list shows (the Player filter). A
 *  highlight without a playback clock (saved before viewdemo_times) is not
 *  counted, and none is when the demo is damaged after its first map: the
 *  highlights are the first map's, and the clock starts over with each. Pure. */
export function afterRollsHittingDamage(demo, tail, isVisible = () => true) {
  if (!isDamagedDemo(demo) || isMultiMapDemo(demo) || !(tail > 0)) return 0;
  const damageAt = demo.damage.read_up_to_secs;
  return (demo.streaks || []).filter((streak) => {
    if (!isVisible(streak)) return false;
    const end = highlightEndSeconds(streak);
    return end !== null && end + tail > damageAt;
  }).length;
}

/** Seconds as the note prints them: one decimal at most, no trailing ".0". */
export function secondsText(seconds) {
  return String(Math.round(seconds * 10) / 10);
}
