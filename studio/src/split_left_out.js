// split_left_out.js
// The maps a Split now left out (native's keep_at_least: maps under a
// minute, almost always the next map loading as the recording stopped), as
// the sentence that ends its done message, so a map is never left out
// without a word (#2368). Also the pieces it found already there from an
// earlier split and didn't write again (SplitDone's `already`), and those it
// found cut short and wrote again (`cut_short`). Used by the Master Queue's
// Split, the Demo Analyzer's Split now and Repair & Split, which all get
// `left_out`, `already` and `cut_short` from split_demo_auto.

import { STRINGS } from './strings.js';
import { durationText } from './time_format.js';
import { fileNameOf } from './path_display.js';

/** '. Left out 1 map under a minute, still in a.dem: dod_x (7.0 s).' for a
 *  split's `left_out` (`[{ map, seconds }]`), `keptIn` naming the demo that
 *  was split; '' when it wrote every map. Pure. */
export function leftOutSentence(leftOut, keptIn) {
  if (!leftOut?.length) return '';
  const S = STRINGS.SPLIT;
  return S.leftOut(leftOut.map((m) => S.leftOutMap(m.map, durationText(m.seconds))), keptIn);
}

/** A split's pieces, in map order: the ones it wrote and the ones already
 *  there from an earlier split (`done.already`, #2368), which the queue
 *  scans and carries work to as it would a piece just written. Pure. */
export function splitPieces(done) {
  return [...(done?.written || []), ...(done?.already || [])].sort((a, b) => a.index - b.index);
}

/** '; a_split1_x.dem was already there from an earlier split' for a split's
 *  `already` pieces (`[{ path }]`); '' when there were none. Pure. */
export function alreadySentence(already) {
  if (!already?.length) return '';
  return STRINGS.SPLIT.alreadySplit(already.map((w) => fileNameOf(w.path)));
}

/** '; the cut-short a_split1_x.dem from an earlier split went to the Recycle
 *  Bin' for a split's `cut_short` files (`[{ path, kept }]`) that did; ''
 *  when there were none. One it couldn't move (`kept` says why) is still
 *  there: the activity log names it. Pure. */
export function cutShortSentence(cutShort) {
  const gone = (cutShort || []).filter((f) => !f.kept);
  return gone.length > 0 ? STRINGS.SPLIT.cutShortReplaced(gone.map((f) => fileNameOf(f.path))) : '';
}

/** The done toast's kind: a warning when a map was left out, so it doesn't
 *  read as every map written. Pure. */
export function splitDoneToastType(leftOut) {
  return leftOut?.length ? 'warning' : 'success';
}
