// find_by_player_logic.js: the pure parts of Find by Player (#2061), no DOM:
// what the search is asked, which folders it starts with, which results the
// project already holds, and the progress line. find_by_player.js draws them.

import { parseSteamIdInput } from './steam_ids.js';
import { folderOf, pathKey } from './path_display.js';
import { splitPieceTable, mapsWithPieces } from './same_highlight.js';
import { BYTES_PER_MB } from './byte_size.js';
import { STRINGS } from './strings.js';
import { endsDiffer } from './demo_identity.js';

/** The match kinds native::player_search::matching::MatchKind sends. */
export const KINDS = Object.freeze(['recorded', 'inHltv', 'inPov']);

/** What was typed as the backend's PlayerQuery: a SteamID in any form
 *  becomes `{ kind: 'steamId', value: <id64> }`, anything else a name; null
 *  when nothing was typed. */
export function playerQuery(text) {
  const typed = String(text ?? '').trim();
  if (!typed) return null;
  const steam = parseSteamIdInput(typed);
  return steam.ok ? { kind: 'steamId', value: steam.id64 } : { kind: 'name', value: typed };
}

/** The folders a search starts with: each folder holding one of the project's
 *  demos, then the pinned folders, each once (any case, either slash), the
 *  project's sorted. A folder inside another listed folder is left out, since
 *  the search walks subfolders. */
export function defaultFolders(demos, pinned = []) {
  const fromProject = [...new Set((demos || []).map((d) => folderOf(d?.path)).filter(Boolean))].sort();
  return withoutNested([...fromProject, ...(pinned || [])]);
}

/** The folder of test-made demos that a search around it leaves out, so picked
 *  itself it is searched on its own (#2135). Mirrors `TEST_DEMO_FOLDER` in
 *  hl-demo-auditor/src/test_demos.rs. */
export const TEST_DEMO_FOLDER = 'dstest';
const inTestFolder = (key) => key.split('\\').includes(TEST_DEMO_FOLDER);

/** `folders` each once, less any inside another of them whose search reads it. */
export function withoutNested(folders) {
  const unique = [];
  const keys = new Set();
  for (const f of folders) {
    const key = pathKey(f).replace(/\\+$/, '');
    if (!key || keys.has(key)) continue;
    keys.add(key);
    unique.push(f);
  }
  const keyOf = (f) => pathKey(f).replace(/\\+$/, '');
  const isRead = (inner, outer) => inner.startsWith(`${outer}\\`) && (inTestFolder(outer) || !inTestFolder(inner));
  return unique.filter((f) => !unique.some((g) => g !== f && isRead(keyOf(f), keyOf(g))));
}

const STEAM_ID64 = /^\d{17}$/;

/** Whether a queued piece could be of the search hit `m`: the same kind of
 *  recording, and the same recorder when both sides name one: by SteamID64
 *  when both have one, else by name, any name the recorder had in the demo (a
 *  piece carries the name they had in its own map, so a rename between maps
 *  must not matter). */
function sameRecording(m, piece) {
  const pov = m.demoType === 'POV';
  if (piece?.is_pov === true && !pov) return false;
  if (piece?.is_pov === false && pov) return false;
  if (!pov) return true;
  if (STEAM_ID64.test(m.recorderId || '') && STEAM_ID64.test(piece?.recorder_id || '')) {
    return m.recorderId === piece.recorder_id;
  }
  const names = [m.recorderName, ...(m.recorderNames || [])].filter(Boolean).map((n) => n.toLowerCase());
  const own = String(piece?.recorder_name || '').toLowerCase();
  return names.length === 0 || !own || names.includes(own);
}

/** How many of the demo's maps have a piece in the queue, as `{ have, of }`,
 *  trying the file name of the copy listed and of each other copy (a row is
 *  listed under one copy's name, and the pieces carry the name Split Maps was
 *  given): a map counts when any copy's name has its piece. */
function piecesOf(m, table) {
  const held = new Set();
  let of = 0;
  for (const path of [m.path, ...(m.copies || [])]) {
    const found = mapsWithPieces({ path, signon_maps: m.maps }, table, (piece) => sameRecording(m, piece));
    if (!found) continue;
    of = found.of;
    found.held.forEach((i) => held.add(i));
  }
  return of ? { have: held.size, of } : null;
}

/** The search's matches as table rows: each with `inProject`, true when a
 *  queued demo has the same content (its `file_key`, and no other end: a
 *  damaged copy in the project is not the whole demo, #1972) or sits at the match's
 *  path or one of its copies', or when the project holds the Split Maps piece
 *  of every one of its maps. A demo with only some of its pieces in gets
 *  `splitPieces: { have, of }` and stays not in project, so it can be ticked;
 *  `splitPieces` is also set when all are in (#2076). A demo the project holds
 *  only at another length (a trim or cut of the same recording, listed in the
 *  match's `otherLengths`, #2075) gets `otherLengthHeld` and stays not in
 *  project too. By content, since a project can hold a demo under another
 *  file name. */
export function rowsFor(matches, demos) {
  const byKey = new Map();
  (demos || []).filter((d) => d?.file_key).forEach((d) => byKey.set(d.file_key, [...(byKey.get(d.file_key) ?? []), d]));
  const paths = new Set((demos || []).map((d) => pathKey(d?.path)).filter(Boolean));
  const sameDemo = (file) => (byKey.get(file.key) ?? []).some((d) => !endsDiffer(d, { file_tail: file.end }));
  const holds = (file) => sameDemo(file) || [file.path, ...(file.copies || [])].some((p) => paths.has(pathKey(p)));
  const table = splitPieceTable(demos);
  return (matches || []).map((m) => {
    const held = holds(m);
    const splitPieces = held ? null : piecesOf(m, table);
    const some = splitPieces && splitPieces.have > 0 ? splitPieces : null;
    const inProject = held || Boolean(some && some.have === some.of);
    const otherLengthHeld = !inProject && (m.otherLengths || []).some(holds);
    return { ...m, inProject, splitPieces: some, otherLengthHeld };
  });
}

/** The rows a search ticks to begin with and "Select all not in project"
 *  ticks: those the project has no part of. A partly held demo, or one held
 *  at another length, is left for the player to tick. */
export function tickedAtStart(rows) {
  return new Set(rows.filter((r) => !r.inProject && !r.splitPieces && !r.otherLengthHeld).map((r) => r.path));
}

/** What a row's In project cell says and its tooltip, as `{ text, title }`. */
export function inProjectCell(row) {
  const s = STRINGS.FIND_BY_PLAYER;
  if (row.splitPieces) {
    const { have, of } = row.splitPieces;
    return have === of
      ? { text: s.IN_PROJECT_SPLIT_PIECES, title: s.IN_PROJECT_SPLIT_PIECES_TITLE }
      : { text: s.splitPiecesSome(have, of), title: s.SPLIT_PIECES_SOME_TITLE };
  }
  if (row.otherLengthHeld) return { text: s.IN_PROJECT_OTHER_LENGTH, title: s.IN_PROJECT_OTHER_LENGTH_TITLE };
  return { text: row.inProject ? s.IN_PROJECT_YES : '', title: '' };
}

/** The progress bar and line for a `player_search_progress` event:
 *  `{ pct, indeterminate, text }`. Listing has no total, so its bar runs
 *  without one; Reading's bar counts bytes. */
export function progressView(p) {
  const s = STRINGS.FIND_BY_PLAYER;
  const total = Number(p?.total) || 0;
  const done = Number(p?.done) || 0;
  if (p?.step === 'reading') {
    const bytesTotal = Number(p.bytesTotal) || 0;
    const bytesDone = Number(p.bytesDone) || 0;
    const mb = (b) => Math.round(b / BYTES_PER_MB);
    return {
      pct: bytesTotal > 0 ? Math.min(100, (bytesDone / bytesTotal) * 100) : 100,
      indeterminate: false,
      text: s.readingLine(done, total, mb(bytesDone), mb(bytesTotal)),
    };
  }
  if (p?.step === 'keying') {
    return { pct: total > 0 ? (done / total) * 100 : 100, indeterminate: false, text: s.keyingLine(done, total) };
  }
  return { pct: 0, indeterminate: true, text: s.listingLine(Number(p?.demosFound) || 0) };
}

/** The line under the table for a finished search's `outcome` and `rows`. */
export function summaryText(outcome, rows, seconds) {
  return STRINGS.FIND_BY_PLAYER.summaryLine({
    matches: rows.length,
    notInProject: rows.filter((r) => !r.inProject).length,
    found: outcome.demosFound ?? 0,
    copies: outcome.copiesSkipped ?? 0,
    otherLengths: rows.reduce((n, r) => n + (r.otherLengths || []).length, 0),
    sameMatches: sameMatchCount(rows),
    fromCache: outcome.fromCache ?? 0,
    readNow: outcome.readNow ?? 0,
    startsRead: outcome.startsRead ?? 0,
    startsUnread: outcome.startsUnread ?? 0,
    inCloud: outcome.inCloud ?? 0,
    unreadable: outcome.unreadable ?? 0,
    testDemos: outcome.testDemos ?? 0,
    notFound: outcome.foldersNotFound ?? [],
    seconds,
    cancelled: Boolean(outcome.cancelled),
  });
}

/** How many matches the rows list more than one recording of (#2119). */
export function sameMatchCount(rows) {
  return new Set((rows || []).map((r) => r.sameMatch).filter(Boolean)).size;
}

/** A row's Same match cell (#2119), as `{ text, title, band, bandTitle }`: the
 *  match's number, the band class its rows share (the two tints taken in turn
 *  so neighbouring matches read apart) and the tooltip on the band. Empty for
 *  a row no other row shares a match with. */
export function sameMatchCell(row) {
  const n = row?.sameMatch;
  if (!n) return { text: '', title: '', band: '', bandTitle: '' };
  const s = STRINGS.FIND_BY_PLAYER;
  return { text: s.matchLabel(n), title: s.MATCH_TITLE, band: n % 2 === 1 ? 'find-by-player-match-odd' : 'find-by-player-match-even', bandTitle: s.MATCH_BAND_TITLE };
}

/** What a row's Type cell says: `POV` when the player recorded the demo,
 *  `Other POV` when it is someone else's POV demo they are in, else `HLTV`. */
export function typeLabel(row) {
  const s = STRINGS.FIND_BY_PLAYER;
  if (row.kind === 'recorded') return s.TYPE_POV;
  if (row.kind === 'inPov') return s.TYPE_OTHER_POV;
  return s.TYPE_HLTV;
}

/** The tooltip on a row's Type cell: who recorded an Other POV demo, else none. */
export function typeTitle(row) {
  return row.kind === 'inPov' && row.recorderName ? STRINGS.FIND_BY_PLAYER.recordedByTitle(row.recorderName) : '';
}
