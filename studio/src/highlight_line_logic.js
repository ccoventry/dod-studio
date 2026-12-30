// highlight_line_logic.js
// What a highlight's line on the new look's Demos page says (highlight_line.js draws
// it), with no DOM: its weapons, how far it is cut, its kills one by one and its word
// for being a clip already.

import { killsWords } from './clips_page_logic.js';
import { highlightStartSeconds } from './highlight_time.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { CURATION, isRangeModified } from './take_index.js';
import { clockFloor } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;

const hasTake = (streak) => [HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.RENDERED].includes(streak.status);

/** `Thompson ×4 · Colt` for the kills the clip keeps. A highlight from before the scan
 *  kept its kills has only the scan's own line. */
export function weaponsText(streak) {
  return killsWords(streak).weapons || streak.timeline_string || STRINGS.HIGHLIGHTS.fallbackKillCount(Number(streak.kill_count) || 0);
}

/** `Kills 2–6 of 7`, or '' for a highlight that keeps all of them. */
export const cutText = (streak) => (isRangeModified(streak) ? killsWords(streak).range : '');

/** Every kill of the highlight, `{ time, weapon, kept }`: when it is on the demo player's
 *  clock, and whether it is inside the Kill Range. */
export function killRows(streak, tickrate) {
  const kills = streak.kills || [];
  const times = streak.viewdemo_times || [];
  const start = streak.start_index ?? 0;
  const end = streak.end_index ?? kills.length - 1;
  // Without a clock of its own, a kill is as long after the first kept one as its time says.
  const from = highlightStartSeconds(streak, tickrate) - (kills[start]?.[1] ?? 0);
  return kills.map(([, at, weapon], i) => ({
    time: clockFloor(times[i] ?? from + at),
    weapon: String(weapon || '').replace(/^Weapon::/, '').trim() || STRINGS.ANALYZER.WEAPON_UNKNOWN,
    kept: i >= start && i <= end,
  }));
}

/**
 * What the line says of the highlight on the Clips page, `{ word, status }`, or null for
 * nothing: its status once it has a take, else that it is there, which a Keep or a Maybe
 * needs no word for. `clip` is clips_page_logic.js's, or null when the page doesn't list it.
 */
export function clipWord(streak, clip) {
  if (!clip) return null;
  if (hasTake(streak)) return { word: streak.status, status: streak.status };
  return [CURATION.KEEP, CURATION.MAYBE].includes(streak.curation) ? null : { word: S.IN_CLIPS, status: null };
}

/** What Demos lets you do about capturing a highlight that has no mark and no take yet:
 *  'tick' or 'untick' it for the next capture. Null for the others: a marked one is ticked
 *  on the Clips page, and so is a new take of a captured one. */
export function tickOffer(streak, clip) {
  if (streak.curation || hasTake(streak) || clip?.keys.length) return null;
  return streak.selected === true ? 'untick' : 'tick';
}
