// vegas_relink_map.js
// The VEGAS relink list (#1514): where each rendered video used to be and
// where it is now, for `vegas/[DoD Studio] Relink Clips.cs`, which swaps every
// old file on an existing VEGAS project for its new one and keeps the edit.
// Pure, so it can be tested on its own; vegas_relink_export.js reads the
// disk and saves it.
//
// The format only grows, like the clip list's (clip_manifest.js): a reader
// ignores fields it doesn't know, and `version` goes up only when a field
// changes meaning.

import { rendersOf, movedFromOf } from './take_renders.js';
import { openProjectText } from './project_file.js';
import { edlDefaultPath, EDL_DEFAULT_FILE_NAME } from './vegas_edl.js';
import { pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

const RELINK_FORMAT = 'dodstudio-relink-map';
const RELINK_VERSION = 1;
const RELINK_DEFAULT_FILE_NAME = 'dod_highlights.relink.json';
const NOT_A_PROJECT_FILE = STRINGS.RENDER.RELINK_NOT_A_PROJECT;
export const RELINK_SAVE_FILTER = { name: 'VEGAS relink list (*.json)', extensions: ['json'] };

/** Every render the project records: `{ takeKey, render }`. */
function allRenders(takeIndex) {
  const map = takeIndex?.takeRenders || {};
  return Object.keys(map)
    .filter((key) => Object.prototype.hasOwnProperty.call(takeIndex, key))
    .flatMap((takeKey) => rendersOf(takeIndex, takeKey).map((render) => ({ takeKey, render })));
}

const renderId = (takeKey, render) => `${takeKey}\u0000${render.started_unix_ms}\u0000${render.stream}`;

/** Whether Find Moved Videos was told to forget the render (#1866): its
 *  video was deleted on purpose, so no clip is moved onto its file. */
const isForgotten = (render) => render?.forgotten === true;

/** A candidate move. `mover` is the render whose file `to` is (see
 *  `mergeMoves`); its size, when Studio knows it, lets the script check the
 *  file there is that video (#1526). A forgotten mover's candidate is marked
 *  `forgotten`: it is never written, but the path it had still counts as
 *  one more video's (#1866). */
function candidate(from, to, why, takeKey, mover) {
  const size = Number.isFinite(mover.output_size_bytes) && mover.output_size_bytes > 0 ? mover.output_size_bytes : null;
  const move = { from, to, why, moverId: renderId(takeKey, mover), size };
  if (isForgotten(mover)) move.forgotten = true;
  return move;
}

/** One move per path the project's renders were moved from (`moved_from`).
 *  A forgotten render's are marked `forgotten` (see `candidate`). */
export function movesFromRecord(takeIndex) {
  return allRenders(takeIndex).flatMap(({ takeKey, render }) => movedFromOf(render)
    .map((from) => candidate(from, render.output_path, 'moved', takeKey, render)));
}

/**
 * The moves an older copy of the project file (`backupText`, its text) gives:
 * each render it records, matched to this project's by take key, start and
 * stream, from its path there (and any `moved_from` it had) to its path now.
 * Returns `{ moves, matched, unmatched, unmatchedPaths }`: renders found in
 * both, and the backup's renders this project no longer has, with every path
 * those had (a clip there may be one of them, see `mergeMoves`). A render
 * the project has forgotten (#1866) is matched, and its moves are marked
 * `forgotten` (see `candidate`). Throws
 * `NOT_A_PROJECT_FILE` on text that isn't a project file.
 */
export function movesFromBackup(takeIndex, backupText) {
  const { data } = openProjectText(backupText);
  if (!data || typeof data !== 'object' || Array.isArray(data)) throw new Error(NOT_A_PROJECT_FILE);
  const saved = data.takeRenders && typeof data.takeRenders === 'object' ? data.takeRenders : {};
  const moves = [];
  const unmatchedPaths = [];
  let matched = 0;
  let unmatched = 0;
  Object.entries(saved).forEach(([takeKey, list]) => {
    if (!Array.isArray(list)) return;
    const now = rendersOf(takeIndex, takeKey);
    list.forEach((old) => {
      if (!old || typeof old.output_path !== 'string' || old.output_path === '') return;
      const current = now.find((r) => r.started_unix_ms === old.started_unix_ms && r.stream === old.stream);
      if (!current) {
        unmatched += 1;
        unmatchedPaths.push(old.output_path, ...movedFromOf(old));
        return;
      }
      matched += 1;
      [old.output_path, ...movedFromOf(old)].forEach((from) => {
        moves.push(candidate(from, current.output_path, 'moved', takeKey, current));
      });
    });
  });
  return { moves, matched, unmatched, unmatchedPaths };
}

/**
 * The moves to write, from `candidates` (any of the builders above): one per
 * `from` path (case and slashes ignored), none from a path to itself.
 *
 * A path more than one video has had (#1526) is never a move: two rename
 * passes that gave a clip a name another clip had before, two clips that
 * swapped names, or a later render saved where an earlier one used to be. A
 * VEGAS clip at that path may be any of them, depending on when the project
 * was last saved, so no move can be right for every project; mapping it
 * anyway put clips on the wrong video. It goes in `reused` instead, with
 * where each of those videos is now, so the script leaves the clip as it is
 * and names it for a check by hand. `alsoHad` are paths renders no longer in
 * the project had (a backup's unmatched renders): a clip at a path one of
 * them had may be that render, so that path is reused too. A forgotten
 * render (#1866) counts as a video that had its paths, so a path it shares
 * is reused too, but a move from it is never written, and its own file
 * (deleted on purpose) is never in `could_be`. A path that only forgotten
 * or gone videos had leaves `could_be` empty: it is then neither a move nor
 * a reused name, like a path only one gone video had.
 *
 * Returns `{ moves: [{ from, to, why, size_bytes? }], reused: [{ path, could_be: [...] }] }`:
 * `size_bytes` is the size Studio recorded for the video at `to`.
 */
export function mergeMoves(takeIndex, candidates, alsoHad = []) {
  // Every video each path has held: renders by their id, gone ones by a tag.
  const hadBy = new Map();
  const had = (path, who) => {
    const key = pathKey(path);
    if (!hadBy.has(key)) hadBy.set(key, new Set());
    hadBy.get(key).add(who);
  };
  const nowAt = new Map();
  allRenders(takeIndex).forEach(({ takeKey, render }) => {
    const id = renderId(takeKey, render);
    if (isForgotten(render)) {
      [render.output_path, ...movedFromOf(render)].forEach((path) => had(path, id));
      return;
    }
    nowAt.set(id, render.output_path);
    had(render.output_path, id);
  });
  const usable = (candidates || []).filter((move) => move.from && move.to && pathKey(move.from) !== pathKey(move.to));
  usable.forEach((move) => {
    if (!move.forgotten) nowAt.set(move.moverId, move.to);
    had(move.from, move.moverId);
  });
  (alsoHad || []).forEach((path) => {
    if (path) had(path, `gone\u0000${pathKey(path)}`);
  });

  const moves = new Map();
  const reused = new Map();
  usable.forEach((move) => {
    const key = pathKey(move.from);
    const who = [...hadBy.get(key)];
    if (who.length === 1) {
      if (!move.forgotten && !moves.has(key)) {
        const written = { from: move.from, to: move.to, why: move.why };
        if (move.size !== null && move.size !== undefined) written.size_bytes = move.size;
        moves.set(key, written);
      }
      return;
    }
    if (reused.has(key)) return;
    const couldBe = [];
    who.forEach((id) => {
      const path = nowAt.get(id);
      if (path && !couldBe.some((p) => pathKey(p) === pathKey(path))) couldBe.push(path);
    });
    // No video still in the project had it (only forgotten or gone ones):
    // no clip there can be pointed anywhere, so it is not listed (#1866).
    if (couldBe.length === 0) return;
    reused.set(key, { path: move.from, could_be: couldBe });
  });
  return { moves: [...moves.values()], reused: [...reused.values()] };
}

/** The file's contents, ready for JSON. `reused` is a field older scripts
 *  ignore, so they leave those clips alone too. */
export function relinkMap(moves, reused = []) {
  return { format: RELINK_FORMAT, version: RELINK_VERSION, moves: moves || [], reused: reused || [] };
}

/** Counts of moves and reused names, for the log and the toast. */
export function moveCounts(moves, reused = []) {
  return { moved: (moves || []).length, reused: (reused || []).length };
}

/** Where the save dialog opens: the folder holding most of the project's
 *  videos now, with the default name. */
export function relinkDefaultPath(takeIndex) {
  const clips = allRenders(takeIndex).map(({ render }) => ({ path: render.output_path }));
  const edl = edlDefaultPath(clips);
  return edl.slice(0, edl.length - EDL_DEFAULT_FILE_NAME.length) + RELINK_DEFAULT_FILE_NAME;
}
