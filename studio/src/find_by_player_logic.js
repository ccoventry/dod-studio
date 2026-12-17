// find_by_player_logic.js: the pure parts of Find by Player (#2061), no DOM:
// what the search is asked, which folders it starts with, which results the
// project already holds, and the progress line. find_by_player.js draws them.

import { parseSteamIdInput } from './steam_ids.js';
import { folderOf, pathKey } from './path_display.js';
import { fileStem } from './same_highlight.js';
import { BYTES_PER_MB } from './byte_size.js';
import { STRINGS } from './strings.js';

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

/** `folders` each once, less any inside another of them. */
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
  return unique.filter((f) => !unique.some((g) => g !== f && keyOf(f).startsWith(`${keyOf(g)}\\`)));
}

/** Whether `demos` hold a Split Maps piece of the demo at `paths`: a queued
 *  demo that plays one map and is named as Split Maps names a piece of it
 *  (`<stem>_split<N>_<map>`, or the older `<stem>_<map>` / `<stem>_<map>_<N>`).
 *  The search reads only a demo's first map, so the name and the piece's own
 *  map decide, as `isSplitPieceOf` does with both sides' maps (#2076). */
export function holdsSplitPieces(paths, demos) {
  const stems = (paths || []).map(fileStem).filter(Boolean);
  return (demos || []).some((d) => {
    const maps = d?.signon_maps || [];
    if (maps.length !== 1) return false;
    const piece = fileStem(d.path);
    const map = String(maps[0]).toLowerCase();
    return stems.some((stem) => {
      if (!piece.startsWith(`${stem}_`) || piece === stem) return false;
      const rest = piece.slice(stem.length + 1);
      return /^split\d+_.+/.test(rest) || rest === map || new RegExp(`^${escapeRegExp(map)}_\\d+$`).test(rest);
    });
  });
}

function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/** The search's matches as table rows: each with `inProject`, true when a
 *  queued demo has the same content (its `file_key`) or sits at the match's
 *  path or one of its copies', or when the project holds its Split Maps pieces
 *  (`splitPieces` is then true too, #2076). By content, since a project can
 *  hold a demo under another file name. */
export function rowsFor(matches, demos) {
  const keys = new Set((demos || []).map((d) => d?.file_key).filter(Boolean));
  const paths = new Set((demos || []).map((d) => pathKey(d?.path)).filter(Boolean));
  return (matches || []).map((m) => {
    const held = keys.has(m.key) || [m.path, ...(m.copies || [])].some((p) => paths.has(pathKey(p)));
    const splitPieces = !held && holdsSplitPieces([m.path, ...(m.copies || [])], demos);
    return { ...m, inProject: held || splitPieces, splitPieces };
  });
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
    fromCache: outcome.fromCache ?? 0,
    readNow: outcome.readNow ?? 0,
    inCloud: outcome.inCloud ?? 0,
    unreadable: outcome.unreadable ?? 0,
    notFound: outcome.foldersNotFound ?? [],
    seconds,
    cancelled: Boolean(outcome.cancelled),
  });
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
