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
// would be only "same victim and weapon". Such a POV demo is matched on the
// server's clock instead (`viewdemo_times`, the demo player's bar), which its
// messages still carry (#1590). It always needs the 3 shared kills, as the
// short-cut rule goes by the recording's own times. One whose kills share those
// times too, and an HLTV demo (two proxies' demos of a match have one server
// clock), matches nothing.
//
// Which one is kept: the most complete (most kills); then a Split Maps piece
// over its original (it plays one map, with no level change, and is what a
// batch captures anyway, #1374); then one that plays (not damaged, missing
// or without camera data); then one whose recording has a clock; then a whole
// copy over a repaired one, whose gap plays as a freeze (givesWayToWhole);
// then the copy holding the owner's work (mark, note, Kill Range, status,
// tick); then the longer recording, one with no connection stall, the older
// file and the path (copy_order.js), so the choice never flips between runs.
// The others are repeats: Review and Select All skip them, and they stay
// tickable by hand.
//
// Nothing is ever written onto a highlight here. When both copies have
// a Review mark or note and they differ, neither is a repeat: both stay, each
// flagged with the other. When only the repeat was answered, the kept
// highlight shows that answer, read-only, until the owner answers it. When
// two repeats were marked differently (Keep on one, Skip on the other), the
// kept highlight says so and counts as unanswered (the owner's call, #1590).
//
// Pure: nothing here touches the page, the disk or the queue.

import { fileNameOf } from './path_display.js';
import { hasWork } from './split_carry.js';
import { CUT_FRAME_TOLERANCE, KILL_TIME_TOLERANCE_SECONDS, hasKillClock, hasServerClock } from './kill_clock.js';
import { bestFirst, first, givesWayToWhole, plays } from './copy_order.js';
import { fileStem, withoutRepairNumber } from './repaired_names.js';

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

/** What a split writes as `_` in a map's name: what Windows refuses in a file name. */
const REFUSED_IN_FILE_NAMES = /[\\/:*?"<>|\u0000-\u001f\u007f-\u009f]/g;

/** A map's name without its folder: a demo's header can hold one. */
export const plainMapName = (map) => fileNameOf(String(map || ''));

/**
 * The names Split Maps gives map `index` of a demo whose file stem is `stem`
 * and whose maps are `maps` (native::demo_split::split_name_at and
 * old_split_name_at): `<stem>_split<N>_<map without its folder and dod_>`,
 * and the older `<stem>_<map>` / `<stem>_<map>_<N>` when the map plays twice.
 */
export function splitPieceStems(stem, maps, index) {
  // The Rust side keeps the map's own case and strips only a lower-case
  // `dod_`; file names are compared lower case, so the names come out lower case.
  const map = plainMapName(maps[index]);
  const short = (map.startsWith('dod_') ? map.slice(4) : map).replace(REFUSED_IN_FILE_NAMES, '_');
  const repeats = maps.filter((m) => plainMapName(m) === map).length > 1;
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
 *  that name is taken (`place_part`, a second split of the same demo). */
function withoutCollisionSuffix(stem) {
  return stem.replace(/ \(\d+\)$/, '');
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
    const wanted = plainMapName(map).toLowerCase();
    const names = pieceNamesOfMap(stem, maps, i, { repaired: true });
    const held = names.some((name) => (table.get(name) || []).some((p) => {
      const played = plainMapName(p.signon_maps?.[0] ?? p.map_name).toLowerCase();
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

/** A kill's seconds from the start of the recording, and on the server's clock. */
const recordingSeconds = (streak, k) => Number(streak.kills[k]?.[1]);
const serverSeconds = (streak, k) => Number(streak.viewdemo_times?.[k]);

/** The time two demos' kills are compared on: the recording's, or the
 *  server's when one of them has no recording clock (`serverOnly`). */
const clockFor = (a, b) => (a.serverOnly || b.serverOnly ? serverSeconds : recordingSeconds);

function sameKill(a, i, b, j, secondsOf) {
  return (a.victims?.[i] ?? '') === (b.victims?.[j] ?? '')
    && a.kills[i]?.[2] === b.kills[j]?.[2]
    && Math.abs(secondsOf(a, i) - secondsOf(b, j)) <= KILL_TIME_TOLERANCE_SECONDS;
}

/**
 * Where `inner`'s kills sit, in a row, in `outer`'s: the index of `inner`'s
 * first kill in `outer`, or -1 when they don't. Both highlights must already
 * be the same recording, map and player; this compares the kills only, at
 * the times `secondsOf(streak, k)` gives (clockFor).
 */
export function killsContainedAt(inner, outer, secondsOf = recordingSeconds) {
  const n = (inner.kills || []).length;
  const m = (outer.kills || []).length;
  if (n === 0 || n > m) return -1;
  for (let at = 0; at + n <= m; at++) {
    let fits = true;
    for (let i = 0; i < n && fits; i++) fits = sameKill(inner, i, outer, at + i, secondsOf);
    if (fits) return at;
  }
  return -1;
}

/** Every highlight with what matching needs, indexed by each kill. */
function indexKills(demos) {
  const entries = [];
  const byKill = new Map();
  demos.forEach((demo) => {
    const kind = recordingKind(demo);
    const map = String(demo.map_name || '').toLowerCase();
    const serverOnly = !hasKillClock(demo);
    if (!kind || !map || (serverOnly && (kind === 'hltv' || !hasServerClock(demo)))) return;
    (demo.streaks || []).forEach((streak) => {
      const player = playerOf(streak);
      if (!player || !(streak.kills || []).length) return;
      const entry = { demo, streak, base: `${kind}|${map}|${player}`, serverOnly };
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
      const secondsOf = clockFor(inner, outer);
      if (outer.demo === inner.demo || !sameKill(inner.streak, 0, outer.streak, k, secondsOf)) return;
      if (killsContainedAt(inner.streak, outer.streak, secondsOf) === k) pairs.push({ inner, outer, at: k });
    });
  });
  return pairs;
}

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

/**
 * Compares two of `demos` by Split Maps: a piece of another here first, except
 * a repaired copy's piece beside a whole copy (givesWayToWhole), and last the
 * demo that such a piece was split from, so the piece still comes before it (not
 * a whole one of that name in another folder).
 * `there` are the ones whose file is.
 */
export function piecesFirst(demos, { there = demos, ...options } = {}) {
  const rank = new Map(demos.map((d) => [d, 0]));
  demos.forEach((piece) => demos.forEach((original) => {
    if (piece === original || !isSplitPieceOf(piece, original, options)) return;
    if (!givesWayToWhole(piece, there)) rank.set(piece, 1);
    else if (!givesWayToWhole(piece, [original])) rank.set(original, -1);
  }));
  return (a, b) => rank.get(b) - rank.get(a);
}

/** Sorts a group best first (the file's header says why this order). */
function keepOrder(group) {
  const inGroup = group.map((e) => e.demo);
  const byPiece = piecesFirst(inGroup);
  const byWhole = first((e) => !givesWayToWhole(e.demo, inGroup));
  const byPlaying = first((e) => plays(e.demo));
  const byClock = first((e) => !e.serverOnly);
  const byWork = first((e) => hasWork(e.streak));
  return bestFirst(group, (a, b) => (b.streak.kills.length - a.streak.kills.length)
    || byPiece(a.demo, b.demo)
    || byPlaying(a, b)
    || byClock(a, b)
    || byWhole(a, b)
    || byWork(a, b));
}

/** A highlight's answer for comparing copies: its Review mark and note. */
function answerOf(streak) {
  const notes = (streak?.notes || '').trim();
  const curation = streak?.curation || null;
  return curation || notes ? { curation, notes } : null;
}

/**
 * What a kept highlight with no answer of its own shows from its repeats'
 * (`answers`, each `{ demo, streak, curation, notes }`, best copy first): one
 * of them, a marked one before one with only a note; or, when their marks
 * differ, `{ differ }`, every marked one, which is no answer.
 */
function answerFromRepeats(answers) {
  const marked = answers.filter((a) => a.curation);
  if (new Set(marked.map((a) => a.curation)).size > 1) return { differ: marked };
  return marked[0] || answers[0];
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
 *   `{ demo, streak, curation, notes }`, the repeat's answer, or to
 *   `{ differ }`, the repeats' answers when their marks differ (answerFromRepeats);
 * - `demos` counts the demos holding a repeat.
 */
export function resolveCopies(groups) {
  const repeats = new Map();
  const conflicts = new Map();
  const answeredElsewhere = new Map();
  groups.forEach((group) => {
    const [kept, ...rest] = keepOrder(group);
    const answers = [];
    rest.forEach((e) => {
      const at = killsContainedAt(e.streak, kept.streak, clockFor(e, kept));
      // A chain whose ends don't hold each other (never seen in real data)
      // is left alone rather than skipped on a guess.
      if (at < 0 || e.demo === kept.demo) return;
      if (answeredDifferently(e.streak, kept.streak)) {
        conflicts.set(e.streak, { otherDemo: kept.demo, other: kept.streak });
        if (!conflicts.has(kept.streak)) conflicts.set(kept.streak, { otherDemo: e.demo, other: e.streak });
        return;
      }
      const answer = answerOf(e.streak);
      if (answer && !answerOf(kept.streak)) answers.push({ demo: e.demo, streak: e.streak, ...answer });
      repeats.set(e.streak, {
        demo: e.demo,
        keptDemo: kept.demo,
        kept: kept.streak,
        number: kept.demo.streaks.indexOf(kept.streak) + 1,
        at,
        piece: isSplitPieceOf(kept.demo, e.demo),
      });
    });
    if (answers.length > 0) answeredElsewhere.set(kept.streak, answerFromRepeats(answers));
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
