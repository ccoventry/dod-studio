// same_highlight.js
// The same highlight in two files of one recording (#1584): a Split Maps
// piece and its original, or a cut-short or rewritten copy. Their bytes
// differ, so the file key (demo_copies.js) misses them, and every highlight
// was reviewed twice.
//
// Same highlight = same recording type, same map, same player and the same
// kills: each kill's victim and weapon, at the same time on the demo's clock
// (within KILL_TIME_TOLERANCE_SECONDS). A highlight that holds only part of
// another's kills, in a row (a copy cut short mid-highlight), is the same
// highlight too, just less complete. The two demos must also share enough of
// them to be one recording (sameRecordingPairs).
//
// Same recording type: both POV demos of one recorder, or both HLTV. POV and
// HLTV of one match are two recordings, never repeats of each other, so they
// never match, whatever their kills (the owner's call on #1584).
//
// The time is the kill's seconds from the start of the recording
// (`kills[i][1]`). A damaged or re-saved demo can carry one time on every
// kill (the bad USB-stick copies, #920), or a few: with no clock, "same kill"
// would be only "same victim and weapon", so a demo whose kills at different
// ticks share their times matches nothing.
//
// Which one is kept: the most complete (most kills); then a Split Maps piece
// over its original (it plays one map, with no level change, and is what a
// batch captures anyway, #1374); then one that plays (not damaged, missing
// or without camera data); then the copy holding the owner's work (mark,
// note, Kill Range, status, tick); then the longer recording, lengths within
// SAME_LENGTH_SHARE of the longest of those tied counting as equal (so
// "longer" means a cut-short copy, not a frame or two from a rewrite); then
// the older file;
// then the path, so the choice never flips between runs. The others
// are repeats: Review and Select All skip them, and they stay tickable by hand.
//
// Nothing is ever written onto a highlight here. When both copies have
// a Review mark or note and they differ, neither is a repeat: both stay, each
// flagged with the other. When only the repeat was answered, the kept
// highlight shows that answer, read-only, until the owner answers it.
//
// Pure: nothing here touches the page, the disk or the queue.

import { hasWork } from './split_carry.js';
import { fileNameOf } from './path_display.js';

/** Seconds two kill times may differ by and still be the same kill. Every
 *  real piece/copy pair agrees to 0.0000 s. A lone kill of two different
 *  recordings can look alike closer than this (0.0056 s in a project of 444
 *  demos, 176 of them HLTV), which is why one is never enough: see
 *  MIN_SHARED_KILLS and isShortCutOf. studio/scripts/copy_survey.mjs
 *  measures both. */
export const KILL_TIME_TOLERANCE_SECONDS = 0.02;

/** Kills two demos must share before they count as one recording, unless
 *  one is named as the other's Split Maps piece or is a short cut of it
 *  (isShortCutOf). One lone kill with the same victim, weapon and time in
 *  two different matches is unlikely, not impossible; three is not a
 *  coincidence. */
const MIN_SHARED_KILLS = 3;

/**
 * Which recording `demo` is, for "same recording type": `pov:<recorder>`
 * (SteamID, else the recorder's name), `hltv`, or null when the scan didn't
 * say (an old project): such a demo never matches anything.
 */
export function recordingKind(demo) {
  if (demo?.is_pov === false) return 'hltv';
  if (demo?.is_pov !== true) return null;
  if (demo.recorder_id) return `pov:${demo.recorder_id}`;
  if (demo.recorder_name) return `pov-name:${demo.recorder_name}`;
  return null;
}

/** The file name without its folder and `.dem`, lower case. */
export function fileStem(path) {
  return fileNameOf(path).replace(/\.dem$/i, '').toLowerCase();
}

/**
 * The names Split Maps gives map `index` of a demo whose file stem is `stem`
 * and whose maps are `maps` (native::demo_split::split_name_at and
 * old_split_name_at): `<stem>_split<N>_<map without dod_>`, and the older
 * `<stem>_<map>` / `<stem>_<map>_<N>` when the map plays twice.
 */
export function splitPieceStems(stem, maps, index) {
  // The Rust side keeps the map's own case and strips only a lower-case
  // `dod_`; file names are compared lower case, so the names come out lower case.
  const map = String(maps[index] || '');
  const short = map.startsWith('dod_') ? map.slice(4) : map;
  const repeats = maps.filter((m) => String(m || '') === map).length > 1;
  return [`${stem}_split${index + 1}_${short}`, repeats ? `${stem}_${map}_${index + 1}` : `${stem}_${map}`]
    .map((name) => name.toLowerCase());
}

/**
 * True when `piece` is a Split Maps piece of `original`: the piece plays one
 * map, the original more than one, and the piece's file has the name a split
 * of the original gives one of its maps. The folder doesn't count: the
 * owner's pieces sit in another install than their originals. With
 * `repaired`, a piece of the original's repaired copy counts too
 * (`isPieceNameOfMap`).
 */
export function isSplitPieceOf(piece, original, options = {}) {
  const maps = original?.signon_maps || [];
  if ((piece?.signon_maps || []).length !== 1 || maps.length < 2) return false;
  const stem = fileStem(original.path);
  const pieceStem = fileStem(piece.path);
  return maps.some((_, i) => isPieceNameOfMap(pieceStem, stem, maps, i, options));
}

/**
 * Whether `pieceStem` is a name Split Maps gives map `index` of the demo with
 * file stem `stem` and maps `maps`; with `repaired`, also of that demo's
 * repaired copy (`<stem>_repaired`, or a later repair's `<stem>_repaired-<n>`,
 * `demo_split_status.rs`). `splitPieceTable` files a later repair's pieces
 * under `<stem>_repaired`, so a lookup by name finds them by that name. The
 * one place the per-map name test lives, for Find by Player and the
 * covered-demos check.
 */
export function isPieceNameOfMap(pieceStem, stem, maps, index, options = {}) {
  const names = pieceNamesOfMap(stem, maps, index, options);
  return names.includes(pieceStem) || (!!options.repaired && names.includes(withoutRepairNumber(pieceStem)));
}

/** Every name `isPieceNameOfMap` accepts for map `index`, for a lookup by name. */
function pieceNamesOfMap(stem, maps, index, { repaired = false } = {}) {
  const stems = repaired ? [stem, `${stem}_repaired`] : [stem];
  return stems.flatMap((s) => splitPieceStems(s, maps, index));
}

/** `stem` without the ` (2)` that Split Maps adds to a piece's name when
 *  that name is taken (`free_path`, a second split of the same demo). */
function withoutCollisionSuffix(stem) {
  return stem.replace(/ \(\d+\)$/, '');
}

/** A piece's `stem` with the number of a later repair taken out, `_repaired-2`
 *  read as `_repaired`: the numbers 2 to 1000 with no leading zero that a
 *  repair gives its copy when `_repaired` is taken (hl_demo_auditor's
 *  `repair_number`). */
function withoutRepairNumber(stem) {
  return stem.replace(/_repaired-([2-9]|[1-9]\d{1,2}|1000)(?=_split)/i, '_repaired');
}

/**
 * The Split Maps pieces in `demos`, looked up by file stem: the demos that play
 * one map (or whose map list an old project never saved), each under its file
 * stem, under it without a ` (2)` collision suffix, and a later repair's
 * piece (`<stem>_repaired-<n>_split…`) under its name with `_repaired`. One
 * pass, so many sources are checked against a big queue without walking it
 * for each (a search can list thousands of demos).
 */
export function splitPieceTable(demos) {
  const table = new Map();
  const file = (stem, d) => {
    if (!table.has(stem)) table.set(stem, []);
    table.get(stem).push(d);
  };
  for (const d of demos || []) {
    const maps = d?.signon_maps;
    if (Array.isArray(maps) ? maps.length !== 1 : !d?.map_name) continue;
    const stem = fileStem(d.path);
    file(stem, d);
    const plain = withoutCollisionSuffix(stem);
    if (plain !== stem) file(plain, d);
    const firstRepair = withoutRepairNumber(plain);
    if (firstRepair !== plain) file(firstRepair, d);
  }
  return table;
}

/**
 * How many of `original`'s maps have their Split Maps piece in the queue:
 * `{ have, of, held }` (`held` the indexes of the maps with a piece), or null
 * when `original` plays fewer than two maps. A piece
 * counts for map `i` when its file name is a name Split Maps gives map `i`
 * (`isPieceNameOfMap`, also for a repaired copy's pieces), it plays that map,
 * it is neither damaged nor missing (a locked row is one the player cannot
 * override, so it needs the strict answer, as `covered_demos.js` does), and
 * `sameRecording(piece)` accepts it (the caller's check of type and recorder,
 * which a search result carries differently from the queue). `table` is
 * `splitPieceTable`.
 */
export function mapsWithPieces(original, table, sameRecording = () => true) {
  const maps = original?.signon_maps || [];
  if (maps.length < 2) return null;
  const stem = fileStem(original.path);
  const heldIndexes = [];
  maps.forEach((map, i) => {
    const wanted = String(map || '').toLowerCase();
    const names = pieceNamesOfMap(stem, maps, i, { repaired: true });
    const held = names.some((name) => (table.get(name) || []).some((p) => {
      const played = String(p.signon_maps?.[0] ?? p.map_name ?? '').toLowerCase();
      return wanted !== '' && played === wanted && !p.damage && !p.missing && sameRecording(p);
    }));
    if (held) heldIndexes.push(i);
  });
  return { have: heldIndexes.length, of: maps.length, held: heldIndexes };
}

/** The player a highlight belongs to: SteamID, else name, else null. */
function playerOf(streak) {
  return streak.steam_id || streak.target_player || null;
}

/** What a kill must share with another to be the same kill, bar its time. */
function killKey(base, streak, k) {
  const kill = streak.kills[k];
  return `${base}|${streak.victims?.[k] ?? ''}|${kill?.[2] ?? ''}`;
}

function sameKill(a, i, b, j) {
  const x = a.kills[i];
  const y = b.kills[j];
  return (a.victims?.[i] ?? '') === (b.victims?.[j] ?? '')
    && x?.[2] === y?.[2]
    && Math.abs(Number(x?.[1]) - Number(y?.[1])) <= KILL_TIME_TOLERANCE_SECONDS;
}

/**
 * Where `inner`'s kills sit, in a row, in `outer`'s: the index of `inner`'s
 * first kill in `outer`, or -1 when they don't. Both highlights must already
 * be the same recording, map and player; this compares the kills only.
 */
export function killsContainedAt(inner, outer) {
  const n = (inner.kills || []).length;
  const m = (outer.kills || []).length;
  if (n === 0 || n > m) return -1;
  for (let at = 0; at + n <= m; at++) {
    let fits = true;
    for (let i = 0; i < n && fits; i++) fits = sameKill(inner, i, outer, at + i);
    if (fits) return at;
  }
  return -1;
}

/** Share of a demo's kill ticks that may carry a time another tick also
 *  carries (within KILL_TIME_TOLERANCE_SECONDS: matching can't tell them
 *  apart either) before the demo counts as having no clock. A real clock
 *  gives every tick its own time. */
const SHARED_TIME_SHARE = 0.5;

/**
 * False when `demo`'s kill clock doesn't tick: half or more of its kills at
 * different ticks carry a time another of them carries too, to within the
 * matching tolerance (a damaged or re-saved demo, #920; one whose few
 * values differ by a hair is as stuck as one with a single value, #1590).
 * Kills at one tick (a grenade's two) count once. True for a demo with
 * fewer than two kill ticks, which has nothing to contradict it. A demo of
 * four or fewer kill ticks with one such pair counts as stuck, on purpose:
 * its highlights are then reviewed twice, never hidden. Over 158 real demos
 * (7 recorders, 10,763 kill ticks) no pair of ticks sat that close.
 */
export function hasKillClock(demo) {
  const timeOfTick = new Map();
  (demo?.streaks || []).forEach((s) => (s.kills || []).forEach((kill) => {
    timeOfTick.set(kill?.[0], Number(kill?.[1]));
  }));
  if (timeOfTick.size < 2) return true;
  const times = [...timeOfTick.values()].sort((a, b) => a - b);
  const near = (a, b) => b - a <= KILL_TIME_TOLERANCE_SECONDS;
  let shared = 0;
  times.forEach((time, i) => {
    if ((i > 0 && near(times[i - 1], time)) || (i < times.length - 1 && near(time, times[i + 1]))) shared += 1;
  });
  return shared < times.length * SHARED_TIME_SHARE;
}

/** Every highlight with what matching needs, indexed by each kill. */
function indexKills(demos) {
  const entries = [];
  const byKill = new Map();
  demos.forEach((demo) => {
    const kind = recordingKind(demo);
    const map = String(demo.map_name || '').toLowerCase();
    if (!kind || !map || !hasKillClock(demo)) return;
    (demo.streaks || []).forEach((streak) => {
      const player = playerOf(streak);
      if (!player || !(streak.kills || []).length) return;
      const entry = { demo, streak, base: `${kind}|${map}|${player}` };
      entries.push(entry);
      streak.kills.forEach((_, k) => {
        const key = killKey(entry.base, streak, k);
        if (!byKill.has(key)) byKill.set(key, []);
        byKill.get(key).push({ entry, k });
      });
    });
  });
  return { entries, byKill };
}

/** Each highlight held whole in a highlight of another demo: `{ inner, outer, at }`. */
function containedPairs({ entries, byKill }) {
  const pairs = [];
  entries.forEach((inner) => {
    const candidates = byKill.get(killKey(inner.base, inner.streak, 0)) || [];
    candidates.forEach(({ entry: outer, k }) => {
      if (outer.demo === inner.demo || !sameKill(inner.streak, 0, outer.streak, k)) return;
      if (killsContainedAt(inner.streak, outer.streak) === k) pairs.push({ inner, outer, at: k });
    });
  });
  return pairs;
}

/** Frames a kill in a short cut may be off the full demo's: cutting a file
 *  off can drop or add one at its start (2 of 12 test cuts were 1 off). */
const CUT_FRAME_TOLERANCE = 2;

/** True when each of `inner`'s kills has the very time of `outer`'s, `at`
 *  on, not just one within the tolerance, and the same frame number (within
 *  CUT_FRAME_TOLERANCE). */
function killsExact(inner, outer, at) {
  return inner.kills.every((kill, i) => {
    const other = outer.kills[at + i];
    return kill[1] === other[1] && Math.abs(kill[0] - other[0]) <= CUT_FRAME_TOLERANCE;
  });
}

/**
 * Whether `demo` is a short cut of the demo it shares `shared` with: all its
 * highlights are in that one, each kill on the same frame and at the same
 * time to the last digit. Tells a cut too short to share MIN_SHARED_KILLS
 * (#1963). A cut whose frames were renumbered isn't told, and stays.
 *
 * Measured with studio/scripts/copy_survey.mjs (2026-12-09) on two sets:
 * - a game folder of 478 demos (427 POV by 35 recorders, 51 HLTV; 447
 *   recordings, since test copies are among them; 26,158 highlight kills):
 *   the 1,537 kills two copies share are all at exactly the same time, and
 *   the closest look-alike in two different recordings is 0.108 s and, of
 *   the 19 within 1 s, 50 frames apart. Among the 21 recorders with several
 *   demos of one map, who alone could be hit in a POV demo: 0.108 s, 703 frames;
 * - one player's project of 444 demos (268 POV, 176 HLTV; 428 recordings):
 *   1,880 shared kills, all exact; 16 look-alikes, the closest 0.0056 s, and
 *   50 frames apart at least.
 * So neither has a false match. The rule can only change a demo with 1 or 2
 * highlight kills: 1 of the 478 and 2 of the 444. It told all 12 cuts made
 * from demos of the first set, and the two real 100-second cuts #1963 names.
 */
function isShortCutOf(demo, shared) {
  return shared.exact && shared.highlights.size === demo.streaks.length;
}

/** The demo pairs that are one recording: enough shared kills, a piece
 *  named as the other's, or a short cut of it. Keyed by both demos. */
function sameRecordingPairs(pairs) {
  const shared = new Map();
  pairs.forEach(({ inner, outer, at }) => {
    if (!shared.has(inner.demo)) shared.set(inner.demo, new Map());
    const row = shared.get(inner.demo);
    if (!row.has(outer.demo)) row.set(outer.demo, { kills: 0, highlights: new Set(), exact: true });
    const entry = row.get(outer.demo);
    entry.kills += inner.streak.kills.length;
    entry.highlights.add(inner.streak);
    entry.exact &&= killsExact(inner.streak, outer.streak, at);
  });
  const accepted = new Map();
  const accept = (a, b) => {
    if (!accepted.has(a)) accepted.set(a, new Set());
    accepted.get(a).add(b);
  };
  shared.forEach((row, a) => row.forEach((entry, b) => {
    const back = shared.get(b)?.get(a)?.kills || 0;
    if (Math.max(entry.kills, back) >= MIN_SHARED_KILLS || isSplitPieceOf(a, b) || isSplitPieceOf(b, a) || isShortCutOf(a, entry)) {
      accept(a, b);
      accept(b, a);
    }
  }));
  return { has: (a, b) => !!accepted.get(a)?.has(b) };
}

/** Joins matched highlights into groups (union-find over entries). */
function groupsOf(pairs) {
  const parent = new Map();
  const find = (e) => {
    while (parent.get(e) !== e) {
      parent.set(e, parent.get(parent.get(e)));
      e = parent.get(e);
    }
    return e;
  };
  pairs.forEach(({ inner, outer }) => {
    [inner, outer].forEach((e) => { if (!parent.has(e)) parent.set(e, e); });
    const a = find(inner);
    const b = find(outer);
    if (a !== b) parent.set(a, b);
  });
  const groups = new Map();
  parent.forEach((_, e) => {
    const root = find(e);
    if (!groups.has(root)) groups.set(root, []);
    groups.get(root).push(e);
  });
  return [...groups.values()];
}

/** A file time to sort by: none sorts last. */
function modifiedSecs(demo) {
  return Number.isFinite(demo.modified_unix_secs) ? demo.modified_unix_secs : Number.MAX_SAFE_INTEGER;
}

/** True when the demo plays as it is: not damaged partway (#811), not
 *  missing from disk (#21), and with its camera data (#1134). */
function plays(demo) {
  return !demo.damage && !demo.missing && demo.no_camera_data !== true;
}

/** Two recordings' lengths (frames) within this share of the longest tied copy count
 *  as the same length: a rewritten copy (converted, patched, probed) gains
 *  or loses a frame or two, a cut-short copy far more. */
const SAME_LENGTH_SHARE = 0.01;

/** The length tie-breakers for items equal on everything before them: the
 *  copies within SAME_LENGTH_SHARE of the longest first, as one equal tier,
 *  then the shorter ones longest first; each tier by `tieBreak`, then older
 *  file first, then by path. Measured against the longest rather than pair
 *  by pair, so three near-equal lengths can't chain into an order that
 *  depends on where the sort starts (#1590). */
function byLengthThenAge(run, demoOf, tieBreak) {
  const frames = (e) => demoOf(e).playback_frames || 0;
  const longest = Math.max(...run.map(frames));
  const equalToLongest = (e) => longest - frames(e) <= longest * SAME_LENGTH_SHARE;
  return [...run].sort((a, b) => (Number(equalToLongest(b)) - Number(equalToLongest(a)))
    || (equalToLongest(a) ? 0 : frames(b) - frames(a))
    || tieBreak(a, b)
    || (modifiedSecs(demoOf(a)) - modifiedSecs(demoOf(b)))
    || String(demoOf(a).path).localeCompare(String(demoOf(b).path)));
}

/** Compares by a yes/no question: the items it is true for come first. */
export function first(yes) {
  return (a, b) => Number(yes(b)) - Number(yes(a));
}

/**
 * `items` best first: by `beforeLength`, then the longer recording, then
 * `tieBreak`, the older file and the path (byLengthThenAge). `demoOf(item)`
 * is the demo an item stands for. Shared by the choice per highlight
 * (keepOrder) and per demo (covered_demos.js).
 */
export function bestFirst(items, beforeLength, { demoOf = (e) => e.demo, tieBreak = () => 0 } = {}) {
  const sorted = [...items].sort(beforeLength);
  const ordered = [];
  for (let from = 0; from < sorted.length;) {
    let to = from + 1;
    while (to < sorted.length && beforeLength(sorted[from], sorted[to]) === 0) to += 1;
    ordered.push(...byLengthThenAge(sorted.slice(from, to), demoOf, tieBreak));
    from = to;
  }
  return ordered;
}

/** Sorts a group best first (the file's header says why this order). */
function keepOrder(group) {
  const isPiece = (e) => group.some((o) => o.demo !== e.demo && isSplitPieceOf(e.demo, o.demo));
  const byPiece = first(isPiece);
  const byPlaying = first((e) => plays(e.demo));
  const byWork = first((e) => hasWork(e.streak));
  return bestFirst(group, (a, b) => (b.streak.kills.length - a.streak.kills.length)
    || byPiece(a, b)
    || byPlaying(a, b)
    || byWork(a, b));
}

/** A highlight's answer for comparing copies: its Review mark and note. */
function answerOf(streak) {
  const notes = (streak?.notes || '').trim();
  const curation = streak?.curation || null;
  return curation || notes ? { curation, notes } : null;
}

/** True when both copies have a mark or note and they differ. */
export function answeredDifferently(a, b) {
  const x = answerOf(a);
  const y = answerOf(b);
  return !!x && !!y && (x.curation !== y.curation || x.notes !== y.notes);
}

/**
 * Every highlight in `demos` another copy of its recording holds whole:
 * `{ inner, outer, at }`, `inner` and `outer` each `{ demo, streak }` and
 * `at` where `inner`'s first kill sits among `outer`'s. Two highlights with
 * the same kills hold each other, so they give two entries.
 */
export function heldByCopies(demos) {
  const pairs = containedPairs(indexKills(demos || []));
  const sameRecording = sameRecordingPairs(pairs);
  return pairs.filter(({ inner, outer }) => sameRecording.has(inner.demo, outer.demo));
}

/**
 * The highlights in `demos` (the queue) that are the same in two or more
 * copies of a recording, as groups of `{ demo, streak }`: the slow half of
 * findSameHighlights, which depends only on the demos' kills. Changes nothing.
 */
export function matchCopies(demos) {
  return groupsOf(heldByCopies(demos));
}

/**
 * Which copy of each group (matchCopies) is kept, and what the others are:
 * the quick half of findSameHighlights, which reads the owner's work and
 * answers, so it is worked out again when those change. Changes nothing.
 *
 * Returns `{ repeats, conflicts, answeredElsewhere, demos }`:
 * - `repeats` maps each repeat highlight (the streak object) to
 *   `{ demo, keptDemo, kept, number, at, piece }`: `kept` is the highlight
 *   used instead, `number` its place in `keptDemo.streaks` (from 1), `at`
 *   where the repeat's first kill sits among the kept one's kills, `piece`
 *   whether the kept demo is a Split Maps piece of the repeat's;
 * - `conflicts` maps both highlights of a pair whose marks or notes differ to
 *   `{ otherDemo, other }`; neither is a repeat;
 * - `answeredElsewhere` maps a kept highlight with no answer of its own to
 *   `{ demo, streak, curation, notes }`, the repeat's answer;
 * - `demos` counts the demos holding a repeat.
 */
export function resolveCopies(groups) {
  const repeats = new Map();
  const conflicts = new Map();
  const answeredElsewhere = new Map();
  groups.forEach((group) => {
    const [kept, ...rest] = keepOrder(group);
    rest.forEach((e) => {
      const at = killsContainedAt(e.streak, kept.streak);
      // A chain whose ends don't hold each other (never seen in real data)
      // is left alone rather than skipped on a guess.
      if (at < 0 || e.demo === kept.demo) return;
      if (answeredDifferently(e.streak, kept.streak)) {
        conflicts.set(e.streak, { otherDemo: kept.demo, other: kept.streak });
        if (!conflicts.has(kept.streak)) conflicts.set(kept.streak, { otherDemo: e.demo, other: e.streak });
        return;
      }
      const answer = answerOf(e.streak);
      if (answer && !answerOf(kept.streak) && !answeredElsewhere.has(kept.streak)) {
        answeredElsewhere.set(kept.streak, { demo: e.demo, streak: e.streak, ...answer });
      }
      repeats.set(e.streak, {
        demo: e.demo,
        keptDemo: kept.demo,
        kept: kept.streak,
        number: kept.demo.streaks.indexOf(kept.streak) + 1,
        at,
        piece: isSplitPieceOf(kept.demo, e.demo),
      });
    });
  });
  const withRepeats = new Set([...repeats.values()].map((r) => r.demo));
  return { repeats, conflicts, answeredElsewhere, demos: withRepeats.size };
}

/** What resolveCopies reads from a group's highlights and demos: when it
 *  changes, the answer may. */
export function workSignature(groups) {
  return JSON.stringify(groups.map((group) => group.map(({ demo, streak }) => [
    hasWork(streak), streak.curation || '', (streak.notes || '').trim(), plays(demo),
  ])));
}

/** matchCopies then resolveCopies: everything at once, for one-off callers and tests. */
export function findSameHighlights(demos) {
  return resolveCopies(matchCopies(demos));
}
