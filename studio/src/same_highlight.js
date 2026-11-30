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
// highlight too, just less complete.
//
// Same recording type: both POV demos of one recorder, or both HLTV. POV and
// HLTV of one match are two recordings, never repeats of each other, so they
// never match, whatever their kills (the owner's call on #1584).
//
// Which one is kept: the most complete (most kills); then a Split Maps piece
// over its original (it plays one map, with no level change, and is what a
// batch captures anyway, #1374); then the older file, the recording rather
// than a copy rewritten later; then the longer recording; then the path, so
// the choice never flips between runs. The others are repeats: Review and
// Select All skip them, and they stay tickable by hand.
//
// Pure: nothing here touches the page, the disk or the queue.

import { isRangeModified } from './take_index.js';
import { fileNameOf } from './path_display.js';

/** Seconds two kill times may differ by and still be the same kill. The
 *  owner's ~0.1 s; real piece/original pairs agree to the hundredth. */
export const KILL_TIME_TOLERANCE_SECONDS = 0.1;

/** Kills two demos must share before they count as one recording, unless
 *  one is named as the other's Split Maps piece. One lone kill with the same
 *  victim, weapon and time in two different matches is unlikely, not
 *  impossible; three is not a coincidence. */
export const MIN_SHARED_KILLS = 3;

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
function fileStem(path) {
  return fileNameOf(path).replace(/\.dem$/i, '').toLowerCase();
}

/**
 * The names Split Maps gives map `index` of a demo whose file stem is `stem`
 * and whose maps are `maps` (native::demo_split::split_name_at and
 * old_split_name_at): `<stem>_split<N>_<map without dod_>`, and the older
 * `<stem>_<map>` / `<stem>_<map>_<N>` when the map plays twice.
 */
export function splitPieceStems(stem, maps, index) {
  const map = String(maps[index] || '').toLowerCase();
  const short = map.replace(/^dod_/, '');
  const repeats = maps.filter((m) => String(m || '').toLowerCase() === map).length > 1;
  return [`${stem}_split${index + 1}_${short}`, repeats ? `${stem}_${map}_${index + 1}` : `${stem}_${map}`];
}

/**
 * True when `piece` is a Split Maps piece of `original`: the piece plays one
 * map, the original more than one, and the piece's file has the name a split
 * of the original gives one of its maps. The folder doesn't count: the
 * owner's pieces sit in another install than their originals.
 */
export function isSplitPieceOf(piece, original) {
  const maps = original?.signon_maps || [];
  if ((piece?.signon_maps || []).length !== 1 || maps.length < 2) return false;
  const stem = fileStem(original.path);
  const pieceStem = fileStem(piece.path);
  return maps.some((_, i) => splitPieceStems(stem, maps, i).includes(pieceStem));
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

/** Every highlight with what matching needs, indexed by each kill. */
function indexKills(demos) {
  const entries = [];
  const byKill = new Map();
  demos.forEach((demo) => {
    const kind = recordingKind(demo);
    const map = String(demo.map_name || '').toLowerCase();
    if (!kind || !map) return;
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

/** The demo pairs that are one recording: enough shared kills, or a piece
 *  named as the other's. Keyed by both demos. */
function sameRecordingPairs(pairs) {
  const shared = new Map();
  pairs.forEach(({ inner, outer }) => {
    if (!shared.has(inner.demo)) shared.set(inner.demo, new Map());
    const row = shared.get(inner.demo);
    row.set(outer.demo, (row.get(outer.demo) || 0) + inner.streak.kills.length);
  });
  const accepted = new Map();
  const accept = (a, b) => {
    if (!accepted.has(a)) accepted.set(a, new Set());
    accepted.get(a).add(b);
  };
  shared.forEach((row, a) => row.forEach((kills, b) => {
    const back = shared.get(b)?.get(a) || 0;
    if (Math.max(kills, back) >= MIN_SHARED_KILLS || isSplitPieceOf(a, b) || isSplitPieceOf(b, a)) {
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

/** Sorts a group best first: most kills, a split piece over its original,
 *  the older file (a rewritten copy, patched, converted or probed, is written
 *  after the recording it copies), the longer recording, then the path. */
function keepOrder(group) {
  const isPiece = (e) => group.some((o) => o.demo !== e.demo && isSplitPieceOf(e.demo, o.demo));
  return [...group].sort((a, b) => (b.streak.kills.length - a.streak.kills.length)
    || (Number(isPiece(b)) - Number(isPiece(a)))
    || (modifiedSecs(a.demo) - modifiedSecs(b.demo))
    || ((b.demo.playback_frames || 0) - (a.demo.playback_frames || 0))
    || String(a.demo.path).localeCompare(String(b.demo.path)));
}

/**
 * Finds every highlight in `demos` (the queue) that another copy of its
 * recording also has, and which copy keeps it.
 *
 * Returns `{ repeats, demos }`: `repeats` maps each repeat highlight (the
 * streak object) to `{ demo, keptDemo, kept, number, at, piece }`: `kept` is
 * the highlight used instead, `number` its row in `keptDemo` (from 1), `at`
 * where the repeat's first kill sits among the kept one's kills, and `piece`
 * whether the kept demo is a Split Maps piece of the repeat's. `demos` counts
 * the demos holding a repeat.
 */
export function findSameHighlights(demos) {
  const index = indexKills(demos || []);
  const pairs = containedPairs(index);
  const sameRecording = sameRecordingPairs(pairs);
  const accepted = pairs.filter(({ inner, outer }) => sameRecording.has(inner.demo, outer.demo));
  const repeats = new Map();
  groupsOf(accepted).forEach((group) => {
    const [kept, ...rest] = keepOrder(group);
    rest.forEach((e) => {
      const at = killsContainedAt(e.streak, kept.streak);
      // A chain whose ends don't hold each other (never seen in real data)
      // is left alone rather than skipped on a guess.
      if (at < 0 || e.demo === kept.demo) return;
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
  return { repeats, demos: withRepeats.size };
}

/** True when the highlight carries Review work: a mark, a note or a Kill Range. */
export function hasReviewWork(streak) {
  return !!streak?.curation || !!(streak?.notes && streak.notes.trim()) || isRangeModified(streak || {});
}

/**
 * Puts a repeat's Review mark, note and Kill Range on the highlight kept in
 * its place, when the kept one has none of its own, so nothing is reviewed
 * twice. The range moves with the kills (`repeat.at`); an untouched range
 * stays untouched. Returns true when it changed `repeat.kept`; the caller
 * redraws it (updateStreakVisuals) and marks the project dirty.
 */
export function applyRepeatWork(from, repeat) {
  const to = repeat.kept;
  if (!hasReviewWork(from) || hasReviewWork(to)) return false;
  if (from.curation) to.curation = from.curation;
  if (from.notes && from.notes.trim()) to.notes = from.notes;
  if (isRangeModified(from)) {
    const last = to.kills.length - 1;
    const fromLast = from.kills.length - 1;
    to.start_index = Math.min(repeat.at + (from.start_index ?? 0), last);
    to.end_index = Math.min(repeat.at + (from.end_index ?? fromLast), last);
  }
  return true;
}
