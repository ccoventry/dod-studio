// likely_keeps_learning.js
// What the player's own Review marks say about the Likely Keeps ticks
// (likely_keeps.js): how often they kept each kind, and at most one change worth
// offering. Counting, with fixed rules and no score, so the panel can say why.
//
// A kind is measured on the marked highlights that no other tick already plays:
// what its own tick adds. Otherwise a big streak's Keep would count for every kind
// in it, and once a review plays likely Keeps first, nearly every mark would be one.
//
// It also keeps the offers from going round in circles. Give what the ticks play a
// worth, ONE_KEPT_IN times its Keeps less its marks: every offer below is made only
// when it raises that worth, so no run of offers comes back to ticks it left.

import { fitsLikely, isLikelyKind, killsOf, LIKELY_KINDS, MIN_KILLS_CHOICES, tagKindsOf, tickedKinds } from './likely_keeps.js';
import { samePlayer } from './split_carry.js';
import { CURATION } from './take_index.js';
import { isSameWeapon } from './weapon_kinds.js';

/** Fewer marks than this say nothing yet. */
export const ENOUGH_MARKS = 10;
/** A kind is worth a tick when one in this many is kept. */
const ONE_KEPT_IN = 4;
/** Keeps a count may be off by before it changes the answer, so a lucky start doesn't. */
const SPARE_KEEPS = 2;

/** Whether two highlights are one moment of a recording: the same player's, the kills
 *  of one a run of the other's, since a newer scan may have added a kill at either end
 *  (one added in the middle counts twice, too rare to look for). */
function isSameMoment(a, b) {
  const [short, long] = killsOf(a) <= killsOf(b) ? [a, b] : [b, a];
  const startsAt = (_kill, from) => short.kills.every(([tick, , weapon], i) => {
    const [otherTick, , otherWeapon] = long.kills[from + i] ?? [];
    const [victim, otherVictim] = [short.victims?.[i], long.victims?.[from + i]];
    return tick === otherTick && isSameWeapon(weapon, otherWeapon) && (!victim || !otherVictim || victim === otherVictim);
  });
  return samePlayer(a, b) && long.kills.some(startsAt);
}

/**
 * The marked highlights to learn from, each moment once: the queue's, then those
 * the review library holds from other projects. `library` is reviewLibraryAll's
 * answer, and `isCleared(streak)` says whether an unmarked highlight of the queue had
 * a mark when the library was read, which that copy still holds. One never marked
 * here leaves another project's mark in. The library has no marks from before it
 * existed (loading a project saves none of its marks), so those count only while their
 * project is open.
 */
export function markedHighlights(demos, library = {}, isCleared = () => false) {
  const byTick = new Map();
  const note = (streak) => streak.kills.forEach(([tick]) => {
    const there = byTick.get(tick);
    if (there) there.push(streak);
    else byTick.set(tick, [streak]);
  });
  const isKnown = (streak) => streak.kills.some(([tick]) => byTick.get(tick)?.some((other) => isSameMoment(other, streak)));
  const found = [];
  const add = (streak) => {
    if (!streak.curation || !killsOf(streak) || isKnown(streak)) return;
    found.push(streak);
    note(streak);
  };
  const queued = demos.flatMap((demo) => demo.streaks || []);
  queued.forEach(add);
  queued.filter((s) => !s.curation && isCleared(s)).forEach(note);
  Object.values(library).forEach((demo) => Object.values(demo.highlights || {}).forEach(add));
  return found;
}

/** `{ marked, kept }` of the marks `wanted` takes. */
function tally(marks, wanted) {
  const of = marks.filter(wanted);
  return { marked: of.length, kept: of.filter((s) => s.curation === CURATION.KEEP).length };
}

const isWorthIt = ({ marked, kept }) => marked >= ENOUGH_MARKS && (kept - SPARE_KEEPS) * ONE_KEPT_IN >= marked;
const isNotWorthIt = ({ marked, kept }) => marked >= ENOUGH_MARKS && (kept + SPARE_KEEPS) * ONE_KEPT_IN < marked;

const without = (ticks, kind) => ({ ...ticks, kinds: ticks.kinds.filter((k) => k !== kind) });

/** How often `kind` was kept, `{ marked, kept }`, where no other tick plays the highlight. */
export function keptOf(marks, kind, ticks) {
  const others = without(ticks, kind);
  return tally(marks, (s) => isLikelyKind(s, kind, ticks) && !fitsLikely(s, others));
}

/** A change to the kills number: when this one isn't worth it, the first higher one
 *  that is, or none; else one lower when the highlights that adds are worth it by
 *  themselves. */
function killsChange(marks, ticks, own) {
  const others = without(ticks, 'kills');
  const ofKills = (isAsked) => tally(marks, (s) => isAsked(killsOf(s)) && !fitsLikely(s, others));
  if (!isNotWorthIt(own)) {
    const lower = ticks.minKills - 1;
    const added = ofKills((n) => n === lower);
    if (!MIN_KILLS_CHOICES.includes(lower) || !isWorthIt(added)) return null;
    return { change: 'lower', kind: 'kills', minKills: lower, ...added };
  }
  const higher = MIN_KILLS_CHOICES.find((min) => min > ticks.minKills && isWorthIt(ofKills((n) => n >= min)));
  return higher ? { change: 'raise', kind: 'kills', minKills: higher, ...own } : { change: 'untick', kind: 'kills', ...own };
}

/** The change to offer for one line, or null. */
function changeFor(marks, kind, ticks) {
  const own = keptOf(marks, kind, ticks);
  if (!ticks.kinds.includes(kind)) return isWorthIt(own) ? { change: 'tick', kind, ...own } : null;
  if (kind === 'kills') return killsChange(marks, ticks, own);
  return isNotWorthIt(own) ? { change: 'untick', kind, ...own } : null;
}

/** Someone who keeps highlights of no kind here as readily has nothing to put first. */
function keepsPlainOnes(marks, ticks) {
  // By the lowest kills number, since the panel may still offer that one.
  const everyKind = { ...ticks, kinds: LIKELY_KINDS, minKills: MIN_KILLS_CHOICES[0] };
  return isWorthIt(tally(marks, (s) => tagKindsOf(s) && !fitsLikely(s, everyKind)));
}

/**
 * What the panel says under the ticks. `state`:
 *  - 'none-ticked': nothing would play;
 *  - 'few-marks': no line has enough marks yet;
 *  - 'change': one change to offer, `{ change: 'tick' | 'untick' | 'lower' | 'raise',
 *    kind, minKills?, marked, kept }`;
 *  - 'fits': a ticked line is kept often enough, and none calls for a change;
 *  - 'nothing': none of these.
 */
export function learnedFrom(marks, ticks) {
  if (!tickedKinds(ticks).length) return { state: 'none-ticked' };
  const lines = LIKELY_KINDS.map((kind) => ({ kind, ...keptOf(marks, kind, ticks) }));
  if (lines.every(({ marked }) => marked < ENOUGH_MARKS)) return { state: 'few-marks' };
  if (keepsPlainOnes(marks, ticks)) return { state: 'nothing' };
  for (const { kind } of lines) {
    const change = changeFor(marks, kind, ticks);
    if (change) return { state: 'change', ...change };
  }
  return { state: lines.some((line) => ticks.kinds.includes(line.kind) && isWorthIt(line)) ? 'fits' : 'nothing' };
}

/** `ticks` with an offered change made. */
export function withChange(ticks, { change, kind, minKills }) {
  if (change === 'untick') return without(ticks, kind);
  if (change === 'tick') return { ...ticks, kinds: [...ticks.kinds, kind] };
  return { ...ticks, minKills };
}
