// split_left_out.js
// The maps a Split now left out (native's keep_at_least: maps under a
// minute, almost always the next map loading as the recording stopped), as
// the sentence that ends its done message, so a map is never left out
// without a word (#2368). Used by the Master Queue's Split, the Demo
// Analyzer's Split now and Repair & Split, which all get `left_out` from
// split_demo_auto.

import { STRINGS } from './strings.js';
import { durationText } from './time_format.js';

/** '. Left out 1 map under a minute, still in a.dem: dod_x (7.0 s).' for a
 *  split's `left_out` (`[{ map, seconds }]`), `keptIn` naming the demo that
 *  was split; '' when it wrote every map. Pure. */
export function leftOutSentence(leftOut, keptIn) {
  if (!leftOut?.length) return '';
  const S = STRINGS.SPLIT;
  return S.leftOut(leftOut.map((m) => S.leftOutMap(m.map, durationText(m.seconds))), keptIn);
}

/** The done toast's kind: a warning when a map was left out, so it doesn't
 *  read as every map written. Pure. */
export function splitDoneToastType(leftOut) {
  return leftOut?.length ? 'warning' : 'success';
}
