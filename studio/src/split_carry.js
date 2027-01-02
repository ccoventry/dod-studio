// split_carry.js
// Carries a split demo's highlight work onto its pieces (#217).
//
// Splitting a demo that recorded more than one map scans each piece into the
// queue in its place, and a scan makes new highlight objects. Everything the
// user did on the original (Review mark, note, status, pick, clip name, Kill
// Range) would go with its row, so this finds each worked-on highlight again
// in a piece and puts that work back.
//
// Which piece: the original's analysis stops at its second signon
// (`analysis::use_segment_boundary`), so its highlights all come from the
// first map, and only the piece the split wrote for map 0 (`Written.index`)
// can hold them. That piece is the original cut off before the second signon,
// so its kills normally have the same ticks and times; the matching below
// still doesn't rely on that.
//
// Same highlight = same player and the same kills: the weapons, and victims
// when both scans name them, in order, with the same gaps between kill times
// (within KILL_GAP_TOLERANCE). Kills are compared across all of a player's
// highlights in the piece, not one at a time, so a life the piece's scan cut
// into two highlights still matches. A pattern that fits more than one place
// (a single Kar kill, say) is settled by the piece's time offset, measured
// from the highlights whose pattern fits exactly one place; if that still
// leaves more than one, or none, the work is reported, never guessed.

import { noteCapturedRange } from './captured_range.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { isRangeModified, streakUid } from './take_index.js';
import { highlightStartSeconds } from './highlight_time.js';
import { KILL_TIME_TOLERANCE_SECONDS, hasKillClock } from './kill_clock.js';
import { clockRound } from './time_format.js';
import { fileNameOf, samePath } from './path_display.js';
import { addSetAside, allHighlights, gaveWayCount, highlightsSetAside, withinRecording } from './set_aside.js';
import { STRINGS } from './strings.js';
import { isPicked } from './capture_pick.js';
import { wasSent } from './batch_highlights.js';

/** Seconds a kill's gap from the first kill may differ by between scans. */
const KILL_GAP_TOLERANCE = 0.5;
export const sameKillGap = (a, b) => Math.abs(a - b) <= KILL_GAP_TOLERANCE;
/** Seconds a candidate's time offset may differ from the piece's. */
const OFFSET_TOLERANCE = 1.0;

export const UNCARRIED_REASON = Object.freeze({
  NO_PIECE: 'no-piece',
  NOT_FOUND: 'not-found',
  OTHER_MOMENT: 'other-moment',
  AMBIGUOUS: 'ambiguous',
  TAKEN: 'taken',
});

/** True when `streak` carries anything the user set (what a split or a rescan carries). */
export function hasWork(streak) {
  if (!streak) return false;
  if (streak.status !== undefined && streak.status !== HIGHLIGHT_STATUS.NONE) return true;
  if (streak.statusByHand || streak.selected === true || streak.curation) return true;
  if (streak.notes && streak.notes.trim()) return true;
  if (streak.clipName && streak.clipName.trim()) return true;
  return isRangeModified(streak);
}

/** Of `streaks`, those with no work on them that a batch still follows: the clip it is
 *  being checked for alone, and what one that was sent captures. */
export function followedWithoutWork(streaks) {
  return (streaks || []).filter((s) => !hasWork(s) && (isPicked(s) || wasSent(s)));
}

/** Same player: SteamID when both have one, else name, else slot. */
export function samePlayer(a, b) {
  if (a.steam_id && b.steam_id) return a.steam_id === b.steam_id;
  if (a.target_player && b.target_player) return a.target_player === b.target_player;
  return a.player_index === b.player_index;
}

/** The pieces that can hold the original's highlights: map 0's, else (no
 *  index, as from an older backend) those on the original's map. */
function candidatePieces(original, pieces) {
  if (pieces.some((p) => Number.isInteger(p.splitIndex))) return pieces.filter((p) => p.splitIndex === 0);
  if (original.map_name) return pieces.filter((p) => p.map_name === original.map_name);
  return pieces;
}

/** One player's kills in a piece, in time order, each knowing its highlight. */
function playerKills(piece, like) {
  const flat = [];
  (piece.streaks || []).forEach((streak) => {
    if (!samePlayer(streak, like)) return;
    (streak.kills || []).forEach((kill, k) => {
      flat.push({ streak, k, time: kill[1], weapon: kill[2], victim: streak.victims?.[k] });
    });
  });
  return flat.sort((x, y) => x.time - y.time);
}

/** Every place in `piece` the original highlight's kills fit. */
function placesFor(original, piece) {
  const kills = original.kills || [];
  if (kills.length === 0) return [];
  const flat = playerKills(piece, original);
  const places = [];
  for (let j = 0; j + kills.length <= flat.length; j++) {
    const fits = kills.every((kill, i) => {
      const f = flat[j + i];
      if (f.weapon !== kill[2]) return false;
      const victim = original.victims?.[i];
      if (victim && f.victim && victim !== f.victim) return false;
      return sameKillGap(f.time - flat[j].time, kill[1] - kills[0][1]);
    });
    if (fits) places.push({ piece, flat, at: j, offset: flat[j].time - kills[0][1] });
  }
  return places;
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
}

/** Where the kills `original`'s take was captured with sit in `target`, or null
 *  when its range isn't known or `target` doesn't hold them all in a row: a
 *  take that no longer fits the highlight says nothing about its Kill Range. */
function capturedIn(target, original, place) {
  const range = original.capturedRange;
  if (!range) return null;
  const kills = place.flat.slice(place.at + range.start, place.at + range.end + 1);
  const start = kills[0]?.k;
  const inRow = kills.length === range.end - range.start + 1 && kills.every((f, i) => f.streak === target && f.k === start + i);
  return inRow ? { start, end: start + kills.length - 1 } : null;
}

/** Where the selected kills (the Kill Range) land: the piece highlight that
 *  holds most of them, and the range in its own kill indices; `captured` is
 *  the take's own range in them (capturedIn). */
function rangeTarget(original, place) {
  const last = Math.max((original.kills || []).length - 1, 0);
  const end = Math.min(original.end_index ?? last, last);
  const start = Math.min(original.start_index ?? 0, end);
  const picked = place.flat.slice(place.at + start, place.at + end + 1);
  const byStreak = new Map();
  picked.forEach((f) => {
    if (!byStreak.has(f.streak)) byStreak.set(f.streak, []);
    byStreak.get(f.streak).push(f.k);
  });
  let best = null;
  byStreak.forEach((ks, streak) => {
    if (!best || ks.length > best.ks.length) best = { streak, ks };
  });
  return {
    target: best.streak,
    start_index: Math.min(...best.ks),
    end_index: Math.max(...best.ks),
    captured: capturedIn(best.streak, original, place),
    narrowed: byStreak.size > 1,
  };
}

/** `written` (a split's Written list, `[{ path, index }]`; a repair alone is
 *  index 0) as matchSplitHighlights' pieces: those in `demos`, the queue. */
export function scannedPieces(written, demos) {
  return written
    .map((w) => {
      const demo = demos.find((d) => samePath(d.path, w.path));
      return demo && { path: demo.path, map_name: demo.map_name, streaks: demo.streaks, splitIndex: w.index };
    })
    .filter(Boolean);
}

/** `written` at the paths of `rows`, the queue's row for each (queue_swap.js):
 *  one can be an identical copy of the file, queued from another folder
 *  (#2444), whose highlights then take the work. */
export function writtenAt(written, rows) {
  return written.map((w, i) => ({ ...w, path: rows[i].path }));
}

/**
 * Of a split's `written` pieces, the one written for map 0 as it is among
 * `demos`, or undefined when there is none (a first map under a minute) or
 * `demos` doesn't hold it. The original stood for its first map only, so that
 * piece is the same part and takes the original's place in its demo group
 * (#2263); Split and Repair & Split both use this rule.
 */
export function firstMapPieceIn(written, demos) {
  const first = written.find((w) => w.index === 0);
  return first && demos.find((d) => samePath(d.path, first.path));
}

/**
 * Matches the original demo's worked-on highlights to the pieces' highlights.
 * `pieces` are the scanned demos, each with `splitIndex` (the split's
 * `Written.index`) when known. The highlights an earlier rescan set aside
 * (set_aside.js) are looked for too: Repair can bring back what a damaged
 * file's scan couldn't read. Those still not found are `uncarried` too: they
 * go on with another demo, which is news. Pure: changes nothing.
 *
 * Resolves `{ carried: [{ from, to, piece, start_index, end_index, captured, narrowed }],
 * joined, uncarried: [{ from, reason }], setAside, holder, withWork }`:
 * addSetAside's lists, and the piece to keep `setAside` with, the one that
 * holds the original's highlights. With no such piece (`holder` null) every
 * worked-on highlight is `uncarried` and nothing is set aside. `pick` is where the
 * highlights a batch follows went that have no work on them, so no count names them.
 */
export function matchSplitHighlights(original, pieces) {
  const own = (original?.streaks || []).filter(hasWork);
  const pick = followedWithoutWork(original?.streaks);
  const aside = highlightsSetAside(original);
  const candidates = candidatePieces(original, pieces || []);
  if (candidates.length === 0) {
    const uncarried = [...own, ...aside].map((from) => ({ from, reason: UNCARRIED_REASON.NO_PIECE }));
    return { carried: [], joined: [], uncarried, setAside: [], holder: null, withWork: uncarried.length };
  }
  const all = { streaks: own.length + aside.length + pick.length > 0 ? allHighlights(original) : [] };
  const result = { carried: [], uncarried: [], holder: candidates[0] };
  const found = { carried: [], uncarried: [] };
  const taken = new Set();
  matchHighlights(all, candidates, own, { taken, result, isSameMoment: isSameKillIn });
  matchHighlights(all, candidates, aside, { taken: null, result: found, isSameMoment: isSameKillIn });
  // By the original's key, as the pieces have their own.
  const { carried, uncarried } = withinRecording(found, original.file_key);
  result.uncarried.push(...uncarried.map((u) => ({ reason: UNCARRIED_REASON.OTHER_MOMENT, ...u })));
  const picked = { carried: [], uncarried: [] };
  matchHighlights(all, candidates, pick, { taken: null, result: picked, isSameMoment: isSameKillIn });
  return Object.assign(addSetAside(result, { carried, uncarried: [] }, taken), { pick: picked.carried });
}

/**
 * A piece of the split may have been in the queue before it, with the user's
 * own work on it since, newer than the original's: one that was there already
 * (SplitDone's `already`, #2368), or one written again over a cut-short file.
 * Each carried entry onto a highlight of such a piece (`queuedPaths`) that has
 * work of its own becomes `joined`, with `queued` set, so applyMatchedWork
 * only fills in what it lacks
 * (covered_demo_work.js's moveWork: its own mark, Kill Range, clip name and
 * status stay, the notes are joined) and the log names what was left behind.
 * They go ahead of the work set aside earlier that is `joined` already: the
 * original's own is newer, so it fills in first, as on a piece not queued.
 * A highlight with no work of its own, or on a piece that wasn't queued, takes
 * the work as before. In place; returns `result`.
 */
export function keepQueuedPieceWork(result, queuedPaths) {
  const queued = (piece) => (queuedPaths || []).some((path) => samePath(path, piece.path));
  const carried = [];
  const joined = [];
  result.carried.forEach((c) => {
    if (queued(c.piece) && hasWork(c.to)) joined.push(Object.assign(c, { queued: true }));
    else carried.push(c);
  });
  result.carried = carried;
  result.joined = [...joined, ...result.joined];
  return result;
}

/**
 * The kill matcher on its own, for a split and a rescan (rescan_carry.js):
 * finds each of `worked` (highlights of `original`) in `candidates`, never on
 * a highlight already in `taken`, and pushes onto `result.carried` /
 * `result.uncarried`. Adds each match's target to `taken`; with `taken` null
 * any highlight will do. A carried entry's `offset` is how much later the
 * candidate has the kills, in seconds.
 */
export function matchByKills(original, candidates, worked, taken, result) {
  const streaks = original?.streaks || [];
  const placesOf = new Map(streaks.map((s) => [s, candidates.flatMap((p) => placesFor(s, p))]));
  // Each piece's offset from the original, from every highlight (worked on or
  // not) with two or more kills that fits exactly one place.
  const offsets = new Map();
  streaks.forEach((s) => {
    const places = placesOf.get(s);
    if ((s.kills || []).length < 2 || places.length !== 1) return;
    const [only] = places;
    if (!offsets.has(only.piece)) offsets.set(only.piece, []);
    offsets.get(only.piece).push(only.offset);
  });
  const pieceOffset = new Map([...offsets].map(([piece, list]) => [piece, median(list)]));

  worked.forEach((from) => {
    const places = placesOf.get(from).filter((p) => !pieceOffset.has(p.piece)
      || Math.abs(p.offset - pieceOffset.get(p.piece)) <= OFFSET_TOLERANCE);
    if (places.length === 0) {
      result.uncarried.push({ from, reason: UNCARRIED_REASON.NOT_FOUND });
      return;
    }
    if (places.length > 1) {
      result.uncarried.push({ from, reason: UNCARRIED_REASON.AMBIGUOUS });
      return;
    }
    const range = rangeTarget(from, places[0]);
    if (taken?.has(range.target)) {
      result.uncarried.push({ from, reason: UNCARRIED_REASON.TAKEN });
      return;
    }
    taken?.add(range.target);
    result.carried.push({ from, to: range.target, piece: places[0].piece, offset: places[0].offset, ...range });
  });
}

/** Where `from`'s kills sit in the one highlight of `pieces` that has them all at
 *  their own moments (`isSameMoment(kill, other, { piece, isRenamed })`, `isRenamed`:
 *  the two name another victim), with any others between,
 *  or null: a newer Studio can read a kill an older one missed in the middle of
 *  a life (#2273). `isPlain` when matchByKills sees it too: none came between,
 *  and no victim has another name now. */
function withMoreBetween(from, pieces, isSameMoment) {
  const kills = from.kills || [];
  const found = pieces.flatMap((piece) => (piece.streaks || []).filter((s) => s.player_index === from.player_index).flatMap((to) => {
    let next = 0;
    const isRenamed = (k, i) => Boolean(from.victims?.[i] && to.victims?.[k] && from.victims[i] !== to.victims[k]);
    const at = kills.map((kill, n) => {
      const find = (takesRenamed) => (to.kills || []).findIndex((other, i) => i >= next && other[2] === kill[2]
        && (takesRenamed || !isRenamed(i, n)) && isSameMoment(kill, other, { piece, isRenamed: isRenamed(i, n) }));
      // One grenade can kill two at one tick: the victim known by name first.
      const named = find(false);
      const k = named < 0 ? find(true) : named;
      next = k < 0 ? Infinity : k + 1;
      return k;
    });
    if (at.length === 0 || at.includes(-1)) return [];
    return [{ to, at, piece, isPlain: at.every((k, i) => (i === 0 || k === at[i - 1] + 1) && !isRenamed(k, i)) }];
  }));
  return found.length === 1 ? found[0] : null;
}

const isSameTick = (kill, other) => kill[0] === other[0];

/**
 * matchByKills, and the kills' own moments (withMoreBetween) where those say
 * more: first for a life the kills alone can't show, as another life can look
 * like the old one, then for what matchByKills didn't find, or not in one place
 * alone. `taken` and `result` are matchByKills'.
 */
export function matchHighlights(original, candidates, worked, { taken, result, isSameMoment = isSameTick }) {
  const look = (entries, skipsPlain) => entries.filter((entry) => {
    const { from } = entry;
    const found = entry.reason === UNCARRIED_REASON.TAKEN ? null : withMoreBetween(from, candidates, isSameMoment);
    if (!found || (skipsPlain && found.isPlain)) return true;
    const { to, at, piece } = found;
    if (taken?.has(to)) {
      entry.reason = UNCARRIED_REASON.TAKEN;
      return true;
    }
    taken?.add(to);
    const range = from.capturedRange;
    const captured = range && at[range.start] !== undefined && at[range.end] !== undefined
      ? { start: at[range.start], end: at[range.end] } : null;
    result.carried.push({
      from, to, piece, narrowed: false, captured, at, offset: to.kills[at[0]][1] - from.kills[0][1],
      start_index: at[from.start_index ?? 0] ?? at[0],
      end_index: at[from.end_index ?? at.length - 1] ?? at.at(-1),
    });
    return false;
  });
  const isTaken = ({ reason }) => reason === UNCARRIED_REASON.TAKEN;
  const left = look(worked.map((from) => ({ from })), true);
  const found = { carried: result.carried, uncarried: [] };
  const unplaced = left.filter((entry) => !isTaken(entry)).map(({ from }) => from);
  if (unplaced.length > 0) matchByKills(original, candidates, unplaced, taken, found);
  result.uncarried.push(...left.filter(isTaken), ...look(found.uncarried, false));
}

/** Whether a kill of a split or repaired demo is the original's: at its tick, or,
 *  as Repair can move the ticks and keeps the times, at its time on a clock that
 *  runs. A different victim is a different kill. */
function isSameKillIn([tick, secs], [otherTick, otherSecs], { piece, isRenamed }) {
  if (isRenamed) return false;
  return tick === otherTick || (Math.abs(secs - otherSecs) <= KILL_TIME_TOLERANCE_SECONDS && hasKillClock(piece));
}

/**
 * Puts each carried highlight's work on its match, Kill Range included,
 * and returns old uid -> new uid for the take index. Callers redraw the
 * matched highlights (updateStreakVisuals) since their range may change.
 */
export function applyCarriedWork(original, carried) {
  const uids = new Map();
  carried.forEach(({ from, to, piece, start_index, end_index, captured }) => {
    if (from.status !== undefined) to.status = from.status;
    if (from.statusByHand) to.statusByHand = true;
    noteCapturedRange(to, captured);
    if (from.selected !== undefined) to.selected = from.selected;
    if (from.notes !== undefined) to.notes = from.notes;
    if (from.clipName !== undefined) to.clipName = from.clipName;
    if (from.curation !== undefined) to.curation = from.curation;
    to.start_index = start_index;
    to.end_index = end_index;
    uids.set(streakUid(original.path, from), streakUid(piece.path, to));
  });
  return uids;
}

/** Everything the user set on a highlight, as text for the activity log and
 *  the question whose marks to use (queue_marks_question.js). A None set by
 *  hand counts, as in hasWork. */
export function workText(s) {
  const last = Math.max((s.kills || []).length - 1, 0);
  const status = s.status ?? HIGHLIGHT_STATUS.NONE;
  return STRINGS.MAIN.splitWorkText({
    curation: s.curation,
    status: status !== HIGHLIGHT_STATUS.NONE || s.statusByHand ? status : undefined,
    picked: s.selected === true,
    range: isRangeModified(s) ? `${(s.start_index ?? 0) + 1}-${(s.end_index ?? last) + 1} of ${last + 1}` : '',
    clipName: s.clipName?.trim(),
    notes: s.notes?.trim(),
  });
}

/** On how many highlights a queued piece's or repaired demo's own work kept
 *  the original's out (`keptOwn`), or gave way to it, as the user answered
 *  (`replaced`, queue_marks_question.js): neither is work set aside earlier. */
export function queuedPieceCounts(result) {
  const met = result.joined.filter((j) => j.queued && j.behind?.length > 0);
  const replaced = met.filter((j) => j.originalWins).length;
  return { keptOwn: met.length - replaced, replaced };
}

/**
 * What a split did with the original's work: the toast (null when nothing
 * had work on it) and the activity log lines, one per highlight whose work
 * didn't carry or whose Kill Range was narrowed, naming its time, player and
 * every piece of work, so nothing goes without a trace.
 */
export function carryReport(original, result, piecePaths) {
  const name = fileNameOf(original.path);
  const kept = result.carried.length + result.joined.length;
  const { keptOwn, replaced } = queuedPieceCounts(result);
  const gaveWay = gaveWayCount(result) - keptOwn - replaced;
  const total = result.withWork;
  if (total === 0) return { toast: null, log: [] };
  const log = [
    STRINGS.MAIN.splitCarryLog(name, kept, total, piecePaths.map(fileNameOf)),
    ...workLossLines(original, result, {
      narrowed: STRINGS.MAIN.splitNarrowedLog,
      uncarried: STRINGS.MAIN.splitUncarriedLog,
      reasons: STRINGS.MAIN.SPLIT_UNCARRIED_REASON,
    }),
  ];
  return {
    toast: {
      text: STRINGS.MAIN.splitCarryToast(name, kept, total, result.holder && fileNameOf(result.holder.path)) + STRINGS.MAIN.leftOutNote(gaveWay)
        + STRINGS.COVERED_DEMOS.queuedPieceNote(keptOwn) + STRINGS.COVERED_DEMOS.queuedPieceReplacedNote(replaced),
      type: kept === total && gaveWay === 0 && keptOwn === 0 ? 'success' : 'warning',
    },
    log,
  };
}

/** The activity log lines for work set aside earlier, or the original's work
 *  onto a piece already in the queue (`queued`), that met other work on its
 *  highlight: what it left alone, and what it replaced. */
function joinedLines({ from, to, piece, behind = [], overruled = null, clip = null, clipDiffers = false, gaveWay = null, queued = false, originalWins = false, own = null }, time, player, repaired) {
  const S = STRINGS.COVERED_DEMOS;
  if (queued) {
    const pieceName = fileNameOf(piece.path);
    if (originalWins) {
      return [
        behind.length > 0 && S.queuedPieceReplacedLog(time, player, pieceName, behind, workText(own), repaired),
        overruled && S.queuedPieceClipLog(time, player, pieceName, { ...overruled, now: to.status }, repaired),
        clipDiffers && S.queuedPieceOwnClipRangeLog(time, player, pieceName, clip, repaired),
      ].filter(Boolean);
    }
    return [
      behind.length > 0 && S.queuedPieceBehindLog(time, player, pieceName, behind, workText(from), repaired),
      overruled && S.queuedPieceStatusLog(time, player, pieceName, { ...overruled, now: to.status }, repaired),
      clipDiffers && S.queuedPieceClipRangeLog(time, player, pieceName, clip, repaired),
    ].filter(Boolean);
  }
  return [
    behind.length > 0 && S.setAsideBehindLog(time, player, behind, workText(from)),
    overruled && S.setAsideStatusLog(time, player, { ...overruled, now: to.status }),
    clipDiffers && S.setAsideClipRangeLog(time, player, clip),
    gaveWay && S.savedGaveWayLog(time, player, fileNameOf(piece.path), gaveWay.parts, workText(gaveWay.saved)),
  ].filter(Boolean);
}

/** Whether `to` has the Kill Range that a joined entry brought: its own can have stayed. */
function hasJoinedRange({ to, start_index, end_index }) {
  return (to.start_index ?? 0) === start_index && (to.end_index ?? (to.kills || []).length - 1) === end_index;
}

/**
 * One activity log line per highlight of `original` whose Kill Range was
 * narrowed, also where its work joined other work, or whose work didn't
 * carry, naming its time, player and all its work, or whose set-aside work
 * met other work on it. For after the work is on (applyMatchedWork). `words` holds
 * the split's, the repair's (with `repaired` set) or the rescan's wording;
 * `result.holder` says whether what didn't carry is set aside.
 */
export function workLossLines(original, result, words) {
  const at = (s) => clockRound(highlightStartSeconds(s, original.tickrate));
  const who = (s) => s.target_player || `player ${s.player_index}`;
  return [
    ...[...result.carried, ...result.joined.filter(hasJoinedRange)].filter((c) => c.narrowed)
      .map((c) => words.narrowed(at(c.from), who(c.from), fileNameOf(c.piece.path))),
    ...result.uncarried.map(({ from, reason }) => words.uncarried(at(from), who(from),
      from.timeline_string || '', words.reasons[reason], workText(from), !!result.holder)),
    ...result.joined.flatMap((j) => joinedLines(j, at(j.from), who(j.from), words.repaired)),
  ];
}
