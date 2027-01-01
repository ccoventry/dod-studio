// take_renders.js
//
// Every video rendered for the project (#1264), kept in the project file so a
// deleted take still lists its videos and a whole project can go to VEGAS.
//
// Same pattern as take_record.js (#439): the project file's `takeIndex` stays
// `take_key -> uid[]`, and the renders live in a sibling `takeRenders` key,
// `take_key -> [{ started_unix_ms, stream, codec, custom_codec_args?, fps,
// output_path, output_size_bytes?, stops_short?, content_hash?, moved_from?,
// forgotten? }]`, oldest first: one entry per finished render, in the shape of
// the take folder's own history (#438), so the render history's line builder
// reads both. Older builds ignore the key (and drop it
// when they save). In memory the map rides on the take index as a
// non-enumerable property, so JSON.stringify of the index never includes it.

import { capturedAtOf } from './take_record.js';
import { pathKey, samePath } from './path_display.js';

const RENDERS = 'takeRenders';

/** The fields a recorded render keeps. */
const RENDER_FIELDS = ['started_unix_ms', 'stream', 'codec', 'custom_codec_args', 'fps', 'output_path', 'output_size_bytes', 'stops_short', 'content_hash'];

/** The index's render map, made on first use. */
function renderMapOf(takeIndex) {
  if (!Object.prototype.hasOwnProperty.call(takeIndex, RENDERS)) {
    Object.defineProperty(takeIndex, RENDERS, { value: {}, enumerable: false, writable: true, configurable: true });
  }
  return takeIndex[RENDERS];
}

/** The videos recorded for `takeKey`, oldest first (empty when none). */
export function rendersOf(takeIndex, takeKey) {
  return takeIndex?.[RENDERS]?.[takeKey] || [];
}

/**
 * How a recorded render's `stream` starts when it was a HUD-only pass. The project
 * records the take folder's history (`attempt_stream` in native's take_cleanup.rs:
 * `hud:<folder>`), not the render list's job label (vegas_edl.js's `HUD_STREAM`).
 */
const HUD_STREAM_PREFIX = 'hud:';

/** Whether a recorded render is the HUD's own video of a Separate HUD take, not the
 *  picture's. */
export const isHudRender = (render) => String(render?.stream || '').startsWith(HUD_STREAM_PREFIX);

const sameRender = (a, b) => a.started_unix_ms === b.started_unix_ms && a.stream === b.stream;

/** Whether `attempt` is a finished render with a video to record. */
function isRecordable(attempt) {
  return !!attempt && typeof attempt.output_path === 'string' && attempt.output_path !== ''
    && Number.isFinite(attempt.started_unix_ms)
    && (attempt.outcome === undefined || attempt.outcome === 'finished');
}

/**
 * Records a finished render of a take the project knows (one `takeIndex`
 * holds). An attempt already recorded (same start and stream) is left as it
 * is. Returns true when the record changed.
 */
export function recordRender(takeIndex, takeKey, attempt) {
  if (!takeIndex || !takeKey || !Object.prototype.hasOwnProperty.call(takeIndex, takeKey)) return false;
  if (!isRecordable(attempt)) return false;
  const list = rendersOf(takeIndex, takeKey);
  if (list.some((known) => sameRender(known, attempt))) return false;
  const render = {};
  RENDER_FIELDS.forEach((field) => {
    const value = attempt[field];
    if (value !== undefined && value !== null && value !== '') render[field] = value;
  });
  renderMapOf(takeIndex)[takeKey] = [...list, render].sort((a, b) => a.started_unix_ms - b.started_unix_ms);
  return true;
}

/** The paths a render had before it was moved (#1514), oldest first. */
export function movedFromOf(render) {
  return Array.isArray(render?.moved_from) ? render.moved_from.filter((p) => typeof p === 'string' && p !== '') : [];
}

/** Adds `oldPath` to the render's `moved_from`, once, and never its current
 *  path (a video moved back where it was). */
function rememberOldPath(render, oldPath) {
  const kept = movedFromOf(render).filter((p) => !samePath(p, render.output_path));
  if (oldPath && !samePath(oldPath, render.output_path) && !kept.some((p) => samePath(p, oldPath))) {
    kept.push(oldPath);
  }
  if (kept.length > 0) render.moved_from = kept;
  else delete render.moved_from;
}

/**
 * Points a recorded render at where a Find Moved Videos scan found it
 * (#1442): `found` is `{ output_path, output_size_bytes, content_hash }`, a
 * field left null keeps what was recorded. `render` is the recorded entry or
 * a copy of it (`projectRenderedVideos`), matched by start and stream. The
 * path it leaves goes on its `moved_from`, so a VEGAS project still pointing
 * there can be relinked (#1514); older builds keep the field as it is (they
 * save a render's entry whole). Returns true when the record changed.
 */
export function relocateRender(takeIndex, takeKey, render, found) {
  const known = rendersOf(takeIndex, takeKey).find((entry) => sameRender(entry, render));
  if (!known || !found) return false;
  const oldPath = known.output_path;
  let changed = false;
  ['output_path', 'output_size_bytes', 'content_hash'].forEach((field) => {
    const value = found[field];
    if (value === undefined || value === null || value === '' || known[field] === value) return;
    known[field] = value;
    changed = true;
  });
  if (known.output_path !== oldPath) rememberOldPath(known, oldPath);
  return changed;
}

/**
 * Forgets a recorded render whose video was deleted on purpose (#1866):
 * marks it `forgotten`, so `projectRenderedVideos` leaves it out and Find
 * Moved Videos and the project's VEGAS export stop counting it. The entry
 * stays, so the take folder's history (`recordTakeFolderRenders`) doesn't
 * add it back; older builds keep the field as it is. `render` is matched by
 * start and stream, as in `relocateRender`. Returns true when the record
 * changed.
 */
export function forgetRender(takeIndex, takeKey, render) {
  const known = rendersOf(takeIndex, takeKey).find((entry) => sameRender(entry, render));
  if (!known || known.forgotten === true) return false;
  known.forgotten = true;
  return true;
}

/** Takes back `forgetRender` (its toast's Undo): the render is listed and
 *  looked for again. Returns true when the record changed. */
export function unforgetRender(takeIndex, takeKey, render) {
  const known = rendersOf(takeIndex, takeKey).find((entry) => sameRender(entry, render));
  if (!known || known.forgotten !== true) return false;
  delete known.forgotten;
  return true;
}

/** Records every finished render in a take folder's history (#438). Returns
 *  how many were new to the project. */
export function recordTakeFolderRenders(takeIndex, takeKey, history) {
  return (history || []).filter((attempt) => recordRender(takeIndex, takeKey, attempt)).length;
}

/** Puts a loaded project's `takeRenders` onto its take index. */
export function attachRenders(takeIndex, saved) {
  if (!saved || typeof saved !== 'object' || Array.isArray(saved)) return;
  Object.entries(saved).forEach(([key, list]) => {
    if (Array.isArray(list)) renderMapOf(takeIndex)[key] = list.filter(isRecordable);
  });
}

/** Carries `from`'s renders for the takes `to` still holds. */
export function carryRenders(from, to) {
  const saved = from?.[RENDERS];
  if (!saved) return;
  Object.keys(saved).forEach((key) => {
    if (Object.prototype.hasOwnProperty.call(to, key)) renderMapOf(to)[key] = saved[key];
  });
}

/** The map to write as the project's `takeRenders`: left out (undefined)
 *  while empty, so a project that never rendered is saved as it was. */
export function rendersToSave(takeIndex) {
  const saved = takeIndex?.[RENDERS];
  if (!saved) return undefined;
  const kept = Object.fromEntries(Object.entries(saved).filter(([, list]) => list.length > 0));
  return Object.keys(kept).length > 0 ? kept : undefined;
}

/**
 * Every video recorded for the project, in movie order: takes by when they
 * were captured (a take with no recorded time ordered by the time in its folder's
 * name, one with neither last, then by key), each take's renders
 * oldest first, the forgotten ones (`forgetRender`) left out. Each is
 * `{ takeKey, uids, ...render }`. Pure: whether a file
 * is still there is the caller's question (`locateRenderedVideos`). The list
 * a whole-project VEGAS export starts from (#1264 part 2).
 */
export function projectRenderedVideos(takeIndex) {
  const keys = Object.keys(takeIndex?.[RENDERS] || {})
    .filter((key) => Object.prototype.hasOwnProperty.call(takeIndex, key));
  const capturedAt = (key) => capturedAtOf(takeIndex, key);
  keys.sort((a, b) => {
    const at = capturedAt(a);
    const bt = capturedAt(b);
    if (at != null && bt != null && at !== bt) return at - bt;
    if ((at == null) !== (bt == null)) return at == null ? 1 : -1;
    return a.localeCompare(b);
  });
  return keys.flatMap((takeKey) => rendersOf(takeIndex, takeKey)
    .filter((render) => render.forgotten !== true)
    .map((render) => ({ takeKey, uids: takeIndex[takeKey], ...render })));
}

/**
 * `videos` (`projectRenderedVideos`) told apart where several had one file name.
 * A render only gets a free name, so the older video was moved or deleted
 * before. An older one of the same take and stream was rendered again, so it is
 * left out; one of another take stays, marked `name_taken`: the file is the
 * newest render's unless its tag says it is that older one, moved back.
 */
export function withoutTakenNames(videos) {
  const newestBy = (keyOf) => {
    const newest = new Map();
    videos.forEach((video) => {
      const known = newest.get(keyOf(video));
      if (!known || video.started_unix_ms > known.started_unix_ms) newest.set(keyOf(video), video);
    });
    return (video) => newest.get(keyOf(video)) === video;
  };
  const isNewestThere = newestBy((video) => pathKey(video.output_path));
  const isTakesNewestThere = newestBy((video) => `${video.takeKey}|${video.stream}|${pathKey(video.output_path)}`);
  return videos
    .filter(isTakesNewestThere)
    .map((video) => (isNewestThere(video) ? video : { ...video, name_taken: true }));
}

/**
 * What `locateRenderedVideos` asks about a finished render: a file tagged as
 * another render is never it. With `bySize`, nor is a file with no tag and
 * another size than recorded.
 */
export function videoToLocate(render, { bySize = false } = {}) {
  return {
    path: render.output_path,
    started_unix_ms: render.started_unix_ms ?? null,
    stream: render.stream || '',
    size_bytes: (bySize && render.output_size_bytes) || null,
    name_taken: render.name_taken === true,
  };
}

/** The videos of `videos` that `located` (same order, the path each is at
 *  now or null) found, each with its current path. */
export function existingVideos(videos, located) {
  return videos
    .map((video, i) => (located?.[i] ? { ...video, output_path: located[i] } : null))
    .filter(Boolean);
}
