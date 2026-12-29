// likely_keeps.js
// Likely Keeps: a review that plays the unmarked highlights of the kinds the
// player ticked, and leaves the rest unmarked in the list for later. It only picks
// what a review plays. It marks, hides and sorts nothing, as the tags don't
// (highlight_tags.js). Pure: the boxes are likely_keeps_panel.js's, and how often
// each kind was kept is likely_keeps_learning.js's.
//
// A kind is told from the whole highlight and not its Kill Range: an unmarked one
// has all its kills in range, and a Keep narrowed to two good kills of five says
// that a five-kill highlight was worth a look.

import { isNoscope } from './highlight_tags.js';
import { isSameWeapon, weaponKind } from './weapon_kinds.js';

/** The kinds that need more than a highlight's kills to tell: a scan's facts
 *  beside them, which the review library keeps as `tag_kinds`. */
const TAG_KINDS = {
  noscope: (s) => (s.kills || []).some(([, , weapon], i) => isNoscope({ weapon, fired: s.shots?.[i] })),
  wallshot: (s) => (s.through || []).includes('wall'),
  headshot: (s) => (s.headshots || []).includes('yes'),
};

const hasTagKind = (kind) => (s) => (s.tag_kinds ? s.tag_kinds.includes(kind) : TAG_KINDS[kind](s));

/** Whether a highlight is of a kind, by the kind's id, in the order the boxes show. */
const IS_KIND = {
  kills: (s, { minKills }) => killsOf(s) >= minKills,
  melee: (s) => (s.kills || []).some(([, , weapon]) => weaponKind(weapon) === 'melee'),
  noscope: hasTagKind('noscope'),
  wallshot: hasTagKind('wallshot'),
  headshot: hasTagKind('headshot'),
  weapon: (s, { weapon }) => (s.kills || []).some(([, , used]) => isSameWeapon(used, weapon)),
};

/** Every kind's id, as the settings file has them. */
export const LIKELY_KINDS = Object.freeze(Object.keys(IS_KIND));

/** The choices of the kills box. */
export const MIN_KILLS_CHOICES = Object.freeze([2, 3, 4, 5, 6]);

/** What a new install starts with (mirrored in settings_manager.rs). `kinds` may
 *  hold an id a newer Studio added, which plays nothing here and is saved back. */
export const DEFAULT_LIKELY = Object.freeze({ kinds: Object.freeze(['kills', 'melee', 'noscope']), minKills: 3, weapon: 'BAR' });

/** How many kills a highlight has. */
export function killsOf(streak) {
  return streak.kills?.length ?? 0;
}

/** Whether `streak` is a `kind` highlight, by the kills and weapon `ticks` name. */
export function isLikelyKind(streak, kind, ticks) {
  return IS_KIND[kind]?.(streak, ticks) === true;
}

/** Whether any ticked kind fits `streak`. */
export function fitsLikely(streak, ticks = DEFAULT_LIKELY) {
  return ticks.kinds.some((kind) => isLikelyKind(streak, kind, ticks));
}

/** The kinds ticked that this build knows. */
export function tickedKinds(ticks) {
  return LIKELY_KINDS.filter((kind) => ticks.kinds.includes(kind));
}

/** The kinds of `streak` that its kills don't tell by themselves, for the review
 *  library, or null when an older scan left out any of what tells them: a kind it
 *  can't tell is not one the highlight isn't. */
export function tagKindsOf(streak) {
  if (streak.tag_kinds) return streak.tag_kinds;
  if (![streak.shots, streak.through, streak.headshots].every((facts) => facts?.length)) return null;
  return Object.keys(TAG_KINDS).filter((kind) => TAG_KINDS[kind](streak));
}
