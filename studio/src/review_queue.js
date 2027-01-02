// review_queue.js
// Review highlights (#623), the pure half: which highlights to send the game,
// and what an answer the game sends back changes on its row.
//
// What an answer changes on the row:
//  - Review mark (#44): Yes = Keep, Maybe = Maybe (#661), No = Skip. The game
//    starts at the queue's first highlight; the Review box's Unmarked is how
//    a second review picks up where the first left off.
//  - Kill Range: the from/to kills given in game
//  - Notes: the note typed in game
// The game's kill range and note form (#1139) sends those two on their own,
// before any answer; they change only the Kill Range and Notes. Either is written
// only when it was changed in game: one changed in Studio meanwhile stays.
//  - Ticked for capture: only when the user turned on "tick Yes" (people who
//    only time demos don't want rows ticked), and never for Maybe. Skip always
//    unticks.
// Status is left alone: it records what the pipeline did, not the user's call.

import { fitsLikely } from './likely_keeps.js';
import { listedStreaks } from './queue_filters.js';
import { mergedNotes, NOTE_SEPARATOR } from './same_highlight_answer.js';
import { streakUid, setCuration, CURATION } from './take_index.js';
import { updateStreakVisuals } from './streak_visuals.js';

/** The game speaks yes/maybe/no; the row keeps Keep/Maybe/Skip. */
const ANSWER_FOR_MARK = { [CURATION.KEEP]: 'yes', [CURATION.MAYBE]: 'maybe', [CURATION.SKIP]: 'no' };
const MARK_FOR_ANSWER = { yes: CURATION.KEEP, maybe: CURATION.MAYBE, no: CURATION.SKIP };

/** Which highlights a review covers, by their Review mark (#661). */
export const REVIEW_COVERS = {
  ALL: 'all',
  UNMARKED: 'unmarked',
  // The unmarked ones of the kinds ticked for it (likely_keeps.js); the rest wait for Unmarked.
  LIKELY: 'likely',
  KEEP: 'keep',
  MAYBE: 'maybe',
  SKIP: 'skip',
  // The highlights ticked for capture: a last look before a batch.
  TICKED: 'ticked',
};

const MARK_FOR_COVERS = {
  [REVIEW_COVERS.KEEP]: CURATION.KEEP,
  [REVIEW_COVERS.MAYBE]: CURATION.MAYBE,
  [REVIEW_COVERS.SKIP]: CURATION.SKIP,
};

/** The demos a review takes: the ticked ones, or with none ticked, every
 *  demo the Master Demo Queue shows under its search and filters. */
export function reviewDemoPaths(checkedPaths, shownPaths) {
  return checkedPaths?.length ? checkedPaths : shownPaths || [];
}

/** A highlight's own Review mark: what a review's box reads by default. */
const ownMark = (streak) => streak.curation;

/** True when a review covering `covers` includes this highlight. `markOf`
 *  gives its Review mark: its own, or (#1584) the answer shown on it from
 *  another copy of the recording. `likely`: Likely Keeps' ticks, the starting ones by default. */
export function coveredByReview(streak, covers = REVIEW_COVERS.ALL, markOf = ownMark, likely = undefined) {
  if (covers === REVIEW_COVERS.LIKELY) return !markOf(streak) && fitsLikely(streak, likely);
  if (covers === REVIEW_COVERS.UNMARKED) return !markOf(streak);
  if (covers === REVIEW_COVERS.TICKED) return !!streak.selected;
  const mark = MARK_FOR_COVERS[covers];
  return mark ? markOf(streak) === mark : true;
}

/** An HLTV demo's highlight: the camera follows no one by itself (#822).
 *  `spectated` comes with a scan since #247; an older project only has the
 *  demo's `is_pov`. */
export function isHltvHighlight(demo, streak) {
  return streak.spectated === true || demo.is_pov === false;
}

/**
 * Whether an HLTV highlight's player is one of `players` (`[{ id, names }]`,
 * the queue's recorders, player_filter.js's groupPlayers), by SteamID when
 * the highlight has one, else by name. `null` takes everyone.
 */
export function hltvPlayerChosen(streak, players) {
  if (!players) return true;
  if (streak.steam_id && players.some((p) => p.id === streak.steam_id)) return true;
  const name = String(streak.target_player || '').trim().toLowerCase();
  return !!name && players.some((p) => (p.names || []).some((n) => n.trim().toLowerCase() === name));
}

/** The HLTV players box's fixed choices; any other value is one recorder's
 *  id (#822). PICKED: the players picked beside the box (#828). */
export const HLTV_PLAYERS = { MISSING: 'missing', RECORDERS: 'recorders', ALL: 'all', PICKED: 'picked' };

/**
 * The queue's recorders who have no POV demo of `hltvDemo`'s half in the
 * queue: the players an HLTV demo stands in for. The half comes from the
 * match grouping (`match_info`, queue_match_groups.js); an HLTV demo it
 * hasn't placed can't say who recorded that half, so it gets every
 * recorder rather than none.
 */
function playersMissingThisHalf(hltvDemo, demos, recorders, recorderOf) {
  const info = hltvDemo?.match_info;
  if (!info || info.half === null || info.half === undefined) return recorders;
  const recordedHere = new Set(
    (demos || [])
      .filter((d) => d !== hltvDemo && d.match_info?.match === info.match && d.match_info?.half === info.half)
      .map((d) => recorderOf(d)?.id)
      .filter(Boolean),
  );
  return recorders.filter((p) => !recordedHere.has(p.id));
}

/**
 * The players an HLTV review covers for the box's `choice`: the recorders
 * missing their POV for that half (the default; a function of the demo),
 * every recorder in the queue, everyone (null), the players picked beside
 * the box (`queue.picked`, any player in the HLTV demos, #828), or the one
 * recorder picked. `queue`: `{ demos, recorderOf, picked }`.
 */
export function hltvPlayersFor(choice, recorders, queue = {}) {
  if (choice === HLTV_PLAYERS.ALL) return null;
  const all = recorders || [];
  if (!choice || choice === HLTV_PLAYERS.MISSING) {
    return (demo) => playersMissingThisHalf(demo, queue.demos, all, queue.recorderOf || (() => null));
  }
  if (choice === HLTV_PLAYERS.RECORDERS) return all;
  if (choice === HLTV_PLAYERS.PICKED) return queue.picked || [];
  return all.filter((p) => p.id === choice);
}

/** The order a demo's highlights play in: by time, or (for an HLTV demo
 *  with several players) one player at a time, players A to Z. */
export const REVIEW_ORDER = { TIME: 'time', PLAYER: 'player' };

const byName = (a, b) => a.player.localeCompare(b.player, undefined, { sensitivity: 'base' });
const byTime = (a, b) => a.kill_times[0] - b.kill_times[0];

/** Sorts one demo's review rows: by first kill, two at the same moment by
 *  player A to Z; or by player, each player's by first kill. The game
 *  seeks to each highlight, backwards as readily as forwards. */
function sortReviewRows(rows, order = REVIEW_ORDER.TIME) {
  return rows.sort(order === REVIEW_ORDER.PLAYER
    ? (a, b) => byName(a, b) || byTime(a, b)
    : (a, b) => byTime(a, b) || byName(a, b));
}

/** Each kill's victim and weapon, as Highlight Details lists them, for the
 *  game's list while the highlight plays (#1140). A scan's `kills[i]` is
 *  `[tick, seconds, weapon]`; `victims[i]` names who died. */
export function reviewKills(streak) {
  return (streak.kills || []).map((kill, i) => ({
    victim: String(streak.victims?.[i] ?? ''),
    weapon: String(kill?.[2] ?? ''),
  }));
}

/**
 * Takes the repeats out of a built review (#1584). `skips` maps a repeat's
 * key to its kept highlight's key (queue_same_highlights.js's reviewSkips);
 * a repeat is left out only when that kept highlight is in this review's own
 * list, so it is played in the repeat's place. A repeat whose kept highlight
 * isn't (its demo not in the review, another mark than the Review box takes,
 * an HLTV player the box didn't pick, a missing demo skipped) is played.
 * Returns buildReviewQueue's result with them gone and counted in `repeats`.
 */
export function dropRepeats(built, skips) {
  const played = withoutRepeats(built.highlights, (h) => h.key, skips);
  return { ...built, highlights: played, repeats: built.highlights.length - played.length };
}

/** dropRepeats' rule on any list; `keyOf(item)` is its highlight's key. */
function withoutRepeats(list, keyOf, skips) {
  if (!skips?.size) return list;
  const listed = new Set(list.map(keyOf));
  return list.filter((item) => !listed.has(skips.get(keyOf(item))));
}

/** A highlight the game can find in its demo: it has a demo-player time for every kill. */
function hasDemoTimes(streak) {
  const times = streak.viewdemo_times || [];
  return times.length > 0 && times.length === (streak.kills || []).length;
}

/**
 * What a review of `checkedPaths`' demos plays, demo by demo: `taken`, `[{ demo,
 * streaks }]`, and what it leaves out (`skipped`, `notChosen`, as buildReviewQueue
 * gives them, with its `covers`, `hltvPlayers` and `likely`).
 */
function takeForReview(demos, checkedPaths, { covers, hltvPlayers, markOf, likely }) {
  const byPath = new Map((demos || []).map((d) => [d.path, d]));
  const taken = [];
  let skipped = 0;
  // HLTV highlights the HLTV box left out, so an empty review can say why.
  let notChosen = 0;
  for (const path of new Set(checkedPaths)) {
    const demo = byPath.get(path);
    if (!demo) continue;
    const players = typeof hltvPlayers === 'function' ? hltvPlayers(demo) : hltvPlayers;
    const streaks = listedStreaks(demo).filter((s) => {
      if (!coveredByReview(s, covers, markOf, likely)) return false;
      if (isHltvHighlight(demo, s) && !hltvPlayerChosen(s, players)) {
        notChosen += 1;
        return false;
      }
      if (!hasDemoTimes(s)) {
        skipped += 1;
        return false;
      }
      return true;
    });
    taken.push({ demo, streaks });
  }
  return { taken, skipped, notChosen };
}

/**
 * How many highlights a review plays: the length of what buildReviewQueue and
 * dropRepeats give for the same demos, boxes and `skips`, without making the
 * rows the game is sent, so it can follow every draw of a long queue.
 */
export function countForReview(demos, checkedPaths, { covers = REVIEW_COVERS.ALL, hltvPlayers = null, markOf = ownMark, likely, skips } = {}) {
  const { taken } = takeForReview(demos, checkedPaths, { covers, hltvPlayers, markOf, likely });
  if (!skips?.size) return taken.reduce((sum, { streaks }) => sum + streaks.length, 0);
  const keys = taken.flatMap(({ demo, streaks }) => streaks.map((s) => streakUid(demo.path, s)));
  return withoutRepeats(keys, (key) => key, skips).length;
}

/**
 * The highlights to review, demo by demo as `checkedPaths` lists them (the
 * queue's order when Review was clicked, #1741): each of those demos' highlights
 * with a Review mark `covers` takes in, in `order` (sortReviewRows); in an HLTV demo, only `hltvPlayers`' (#822: a
 * list, a function of the demo giving one, or null = everyone's), each with
 * the player the game's camera goes on. A highlight with no demo-player
 * times (a project saved before they existed) can't be found in the demo,
 * so it is counted in `skipped` instead. `how` is the order, or
 * `{ order, markOf, likely }` when the Review box reads marks through `markOf`
 * or plays Likely Keeps by `likely`'s ticks (coveredByReview).
 */
export function buildReviewQueue(demos, checkedPaths, covers = REVIEW_COVERS.ALL, hltvPlayers = null, how = REVIEW_ORDER.TIME) {
  const { order = REVIEW_ORDER.TIME, markOf = ownMark, likely } = typeof how === 'object' && how ? how : { order: how };
  const { taken, skipped, notChosen } = takeForReview(demos, checkedPaths, { covers, hltvPlayers, markOf, likely });
  const highlights = [];
  for (const { demo, streaks } of taken) {
    const rows = [];
    for (const streak of streaks) {
      const times = streak.viewdemo_times;
      const kills = streak.kills;
      const last = times.length - 1;
      const to = Math.min(streak.end_index ?? last, last);
      const from = Math.min(streak.start_index ?? 0, to);
      const hltv = isHltvHighlight(demo, streak);
      // Each kill's time in the recording, which Highlight Details' Dur.
      // column measures with, so the game's box says the same (#1601). None
      // unless every kill has a number: a missing time would reach Rust as null
      // and fail the whole queue, and a null one would count as 0; none lets
      // the game use its own clock.
      const seconds = kills.map((kill) => kill?.[1]);
      rows.push({
        demo: demo.path,
        key: streakUid(demo.path, streak),
        // The game's box names whose highlight it is (#1601): the scan's
        // player, or a POV demo's recorder for a highlight saved without one.
        player: streak.target_player || (hltv ? '' : demo.recorder_name || ''),
        kill_times: times,
        kill_seconds: seconds.every(Number.isFinite) ? seconds : [],
        from: from + 1,
        to: to + 1,
        // As the Review box reads it: a mark shown from another copy answers it too (#1584).
        answered: ANSWER_FOR_MARK[markOf(streak)] ?? null,
        note: streak.notes || '',
        // The game numbers players from 1; the scan from 0 (as capture does).
        spectate: hltv && Number.isInteger(streak.player_index) ? streak.player_index + 1 : null,
        // Listed on the game screen while the highlight plays (#1140).
        kills: reviewKills(streak),
      });
    }
    highlights.push(...sortReviewRows(rows, order));
  }
  return { highlights, skipped, notChosen };
}

/** The longest note the game keeps (goldsrc-hooks/src/review.rs's NOTE_MAX). */
const GAME_NOTE_MAX = 500;

/** `note` as the game sends it back untouched: one line, cut to what it keeps
 *  (native/src/review_queue.rs's `field`, then the game's own `clean_note`). */
function asGameNote(note) {
  const line = String(note || '').replace(/\p{Cc}/gu, ' ').trim();
  return [...line].slice(0, GAME_NOTE_MAX).join('').trim();
}

/** `highlights` as the game gets them: a note is cut to what the game can send back. Its box
 *  would show all of it, and what was typed or taken out past that would be lost there. */
export const forGame = (highlights) => highlights.map((h) => ({ ...h, note: asGameNote(h.note) }));

/** What of `note` the game never had: all from where the game's own ends, a space there too. */
function pastGameNote(note) {
  const rest = [...String(note || '').replace(/^[\s\p{Cc}]+/u, '')].slice([...asGameNote(note)].length).join('');
  return rest.trim() && rest;
}

/**
 * What the game holds of the `highlights` a review was sent with
 * (buildReviewQueue's), by key: `{ from, to, note }`, with what its row had then:
 * the whole note (`rowNote`, and `rest`, the end the game never had) and, from
 * `demos`, the `mark`. The game answers from its own copy of them, so
 * applyReviewEdit tells by this what was changed there from what was changed here
 * since. It notes in it what the game sent last, and applyReviewAnswer the mark it set.
 * What was held before that is its `past`, for a row from an older save (heldFor).
 */
export function heldByGame(highlights, demos = []) {
  const marks = new Map(demos.flatMap((demo) => (demo.streaks || []).map((s) => [streakUid(demo.path, s), s.curation])));
  return new Map(highlights.map(({ key, from, to, note }) => [key, {
    from, to, note: asGameNote(note), rowNote: note || '', rest: pastGameNote(note), mark: marks.get(key) ?? null,
  }]));
}

/**
 * What `held` has of the highlight `key` for its row `streak`, or undefined. Studio can close
 * with what the game sent not saved: for one kept from then (review_held_store.js) a row that
 * is as the game had it at any time wasn't changed here, so that is what counts.
 */
function heldFor(held, key, streak) {
  const { past = [], isKept, ...last } = held.get(key) ?? {};
  if (!held.has(key)) return undefined;
  const values = [last, ...past];
  const as = (isRows) => (isKept && values.find(isRows)) || last;
  const { from, to } = as((was) => isSameRange(streak, was, rangeHere(streak)));
  const { note, rowNote, rest } = as((was) => was.rowNote === (streak.notes || ''));
  const { mark } = as((was) => was.mark === (streak.curation ?? null));
  return { from, to, note, rowNote, rest, mark, past: values };
}

/** The note for a row that has `ours` once the game sends `theirs`, which isn't what it had
 *  before, as `{ text }` with the `rowNote` and `rest` to hold for it (heldByGame's). One
 *  changed only there is the game's, with the end it never had; with a change on both sides
 *  neither is lost. `before` is the highlight's in `held`, undefined when it isn't known. */
function noteAfter(ours, theirs, before) {
  // Nothing of a joined note is only the game's but its own part.
  const joined = (text) => ({ text, rowNote: null, rest: '' });
  const part = `${NOTE_SEPARATOR}${before?.note}`;
  if (before?.note && ours.endsWith(part)) return joined(mergedNotes(ours.slice(0, -part.length), theirs));
  if (before && ours === before.rowNote) {
    const text = theirs && theirs + before.rest;
    return { text, rowNote: text, rest: text && before.rest };
  }
  if (theirs === asGameNote(ours)) return { text: ours, rowNote: ours, rest: pastGameNote(ours) };
  return joined(mergedNotes(ours, theirs));
}

/**
 * Puts a kill range and note from the game on its row (`{ demo, key, from,
 * to, note }`, kills from 1, held to the highlight's): what the game's form
 * saves without an answer (#1139), and the first half of every answer. Only
 * what was changed in the game since `held` (heldByGame's) is written: every
 * answer carries both, and the row can have another range or note by now. Of a
 * highlight not in `held`, every kill and no note say nothing, and two notes are
 * joined. The Review mark and the tick are left alone.
 *
 * `stayed` comes with what an earlier review left: lines from while Studio was
 * closed, with no time on them. A Kill Range changed on both sides then stays as it
 * is here, and its highlight's key goes in `stayed`. Returns the streak, or null
 * when the demo or highlight is no longer in the queue.
 */
export function applyReviewEdit(demos, edit, { held = new Map(), stayed = null } = {}) {
  const demo = (demos || []).find((d) => d.path === edit.demo);
  if (!demo) return null;
  const streak = (demo.streaks || []).find((s) => streakUid(demo.path, s) === edit.key);
  if (!streak) return null;
  const before = heldFor(held, edit.key, streak);
  const note = asGameNote(edit.note);
  const ours = streak.notes || '';
  const { text, rowNote, rest } = before?.note === note ? { ...before, text: ours } : noteAfter(ours, note, before);
  held.set(edit.key, { mark: before?.mark ?? null, from: edit.from, to: edit.to, note, rowNote, rest, past: before?.past ?? [] });
  // Not known: taken to have been sent with every kill.
  const sent = before ?? { from: 1, to: (streak.kills || []).length };
  if (!isSameRange(streak, sent, edit)) {
    const here = rangeHere(streak);
    if (stayed && !isSameRange(streak, sent, here)) {
      if (!isSameRange(streak, edit, here)) stayed.add(edit.key);
    } else {
      putRange(streak, edit);
    }
  }
  // A row that never had a note stays without the field: an `undefined`
  // turned into '' is a change nobody made (#1590).
  if (text !== ours) streak.notes = text;
  return streak;
}

/** The first and last kill, from 0, of a `from` and `to` of `streak`'s kills. */
function killsOf(streak, { from, to }) {
  const last = Math.max((streak.kills || []).length - 1, 0);
  const start = Math.min(Math.max((from || 1) - 1, 0), last);
  return [start, Math.min(Math.max((to || 1) - 1, start), last)];
}

/** `streak`'s Kill Range as the game counts it. */
const rangeHere = (streak) => ({ from: (streak.start_index ?? 0) + 1, to: (streak.end_index ?? (streak.kills || []).length - 1) + 1 });

const isSameRange = (streak, a, b) => String(killsOf(streak, a)) === String(killsOf(streak, b));

/** Sets `streak`'s Kill Range to the game's `from` and `to`. */
function putRange(streak, range) {
  const [start, end] = killsOf(streak, range);
  const moved = streak.start_index !== start || streak.end_index !== end;
  streak.start_index = start;
  streak.end_index = end;
  // The derived fields (ticks, count, duration, timeline) follow the range,
  // as for every other range edit (#1396).
  if (moved) updateStreakVisuals(streak);
}

/**
 * Puts one answer on its row; `tickYes` also ticks a Yes row for capture, and
 * `held` and `stayed` are applyReviewEdit's: a mark given here since what an
 * earlier review left stays, its tick too. Returns the streak, or null when the
 * demo or highlight is no longer in the queue.
 */
export function applyReviewAnswer(demos, answer, { tickYes = false, held = new Map(), stayed = null } = {}) {
  const streak = applyReviewEdit(demos, answer, { held, stayed });
  if (!streak) return null;
  const mark = MARK_FOR_ANSWER[answer.verdict] ?? CURATION.SKIP;
  const sent = held.get(answer.key);
  const here = streak.curation ?? null;
  if (stayed && here !== sent.mark) {
    if (here !== mark) stayed.add(answer.key);
    return streak;
  }
  sent.mark = mark;
  setCuration(streak, mark);
  if (mark === CURATION.KEEP && tickYes) streak.selected = true;
  return streak;
}

/** Shortest gap worth fast-forwarding: a highlight's own margins (2 s after
 *  a kill, 4 s before the next) leave nothing to speed up at 6 s or less. */
export const MIN_FAST_FORWARD_GAP = 7;

/**
 * The gap setting to send the game (#665): seconds between kills above which
 * the stretch plays fast, or null to play every gap at normal speed. A blank
 * or unreadable box falls back to 8; the value is held to 7..120.
 */
export function fastForwardGap(enabled, rawValue) {
  if (!enabled) return null;
  const seconds = Number.parseFloat(rawValue);
  if (!Number.isFinite(seconds)) return 8;
  return Math.max(MIN_FAST_FORWARD_GAP, Math.min(seconds, 120));
}
