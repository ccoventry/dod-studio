// take_record.js
//
// How and when each take was captured (#439), kept apart from the take index.
//
// The project file's `takeIndex` stays what it always was, `take_key -> uid[]`,
// because older Studio builds read it as exactly that and an object there
// breaks them (the owner moves between release, dev and test builds on one
// project). The capture facts live in a sibling `takeCaptures` key,
// `take_key -> { session_id, captured_at, capture_mode, capture_fps,
// take_folder, settings }`, which older builds ignore (and drop when they save).
//
// `settings` is everything else the capture used, with a hash over it (part of
// #1085): the backend builds it from the batch's own config
// (`native::hlcr::take_settings`) and it is stored as it arrives. A field
// inside an entry, not a new top-level key, so every build that knows
// `takeCaptures` keeps it (attachCaptures and carryCaptures keep whole
// entries). A take without it was captured before
// it existed: "not recorded", never a difference.
//
// `gone`, only ever true, says Studio deleted the take (gone_takes.js). Older
// builds keep it and take no notice.
//
// In memory the map rides on the take index object as a non-enumerable
// property, so every module that already passes the index around reaches it
// without new plumbing, and JSON.stringify of the index never includes it.

import { effectiveAgrFps } from './agr_rate.js';

const CAPTURES = 'takeCaptures';

/** The capture facts a record keeps. */
const CAPTURE_FIELDS = ['session_id', 'captured_at', 'capture_mode', 'capture_fps', 'take_folder', 'settings'];

/** The index's capture map, made on first use. */
function captureMapOf(takeIndex) {
  if (!Object.prototype.hasOwnProperty.call(takeIndex, CAPTURES)) {
    Object.defineProperty(takeIndex, CAPTURES, { value: {}, enumerable: false, writable: true, configurable: true });
  }
  return takeIndex[CAPTURES];
}

/** What is known of how `takeKey` was captured, or undefined. */
export function captureOf(takeIndex, takeKey) {
  return takeIndex?.[CAPTURES]?.[takeKey];
}

/**
 * When the session folder's name says its take was captured: Studio names it
 * `session_YYYYMMDD_HHMMSS` in local time (capture_pane.js). Epoch
 * milliseconds, or undefined when the text holds no such name or the date is
 * not a real one.
 */
export function sessionFolderTime(text) {
  const m = /session_(\d{4})(\d{2})(\d{2})_(\d{2})(\d{2})(\d{2})/.exec(String(text || ''));
  if (!m) return undefined;
  const [year, month, day, hour, minute, second] = m.slice(1).map(Number);
  const date = new Date(year, month - 1, day, hour, minute, second);
  const real = date.getFullYear() === year && date.getMonth() === month - 1 && date.getDate() === day
    && date.getHours() === hour && date.getMinutes() === minute && date.getSeconds() === second;
  return real ? date.getTime() : undefined;
}

/**
 * When `takeKey` was captured: its recorded time, else the time in its take
 * folder's name, else in the take key's own session folder; undefined when
 * none says (movie order puts those last).
 */
export function capturedAtOf(takeIndex, takeKey) {
  const record = captureOf(takeIndex, takeKey);
  if (record?.captured_at != null) return record.captured_at;
  return sessionFolderTime(record?.take_folder) ?? sessionFolderTime(takeKey);
}

/**
 * When the session that captured `takeKey` began, which no render of the
 * take can be older than; undefined when neither its folder nor its key says.
 * The name holds the PC's local time, and reads as later than it was on one
 * that has gone west since: never after the time noted as the take was
 * checked, then. A render from before that, or any early one of a take with
 * no noted time, can then be left out, and its clip stays Captured.
 */
export function sessionBeganAt(takeIndex, takeKey) {
  const record = captureOf(takeIndex, takeKey);
  const named = sessionFolderTime(record?.take_folder) ?? sessionFolderTime(takeKey);
  return named === undefined ? undefined : Math.min(named, record?.captured_at ?? named);
}

/**
 * Records the capture facts in `meta` for `takeKey`. A fact that is known
 * overwrites the old one (a re-capture into the same key is the newer
 * capture); an unknown one leaves it.
 */
export function recordCapture(takeIndex, takeKey, meta) {
  if (!takeIndex || !takeKey || !meta) return;
  const record = { ...captureOf(takeIndex, takeKey) };
  CAPTURE_FIELDS.forEach((field) => {
    const value = meta[field];
    if (value !== undefined && value !== null && value !== '') record[field] = value;
  });
  if (Object.keys(record).length > 0) captureMapOf(takeIndex)[takeKey] = record;
}

/** Whether Studio deleted `takeKey`'s take and no scan has found it since. */
export const isTakeGone = (takeIndex, takeKey) => captureOf(takeIndex, takeKey)?.gone === true;

/** Notes that `takeKey`'s take is `gone`, or there again. Only for a take the
 *  project knows. Returns true when that is news. */
export function setTakeGone(takeIndex, takeKey, gone) {
  if (!Object.prototype.hasOwnProperty.call(takeIndex || {}, takeKey) || isTakeGone(takeIndex, takeKey) === gone) return false;
  const { gone: _before, ...record } = captureOf(takeIndex, takeKey) || {};
  captureMapOf(takeIndex)[takeKey] = gone ? { ...record, gone } : record;
  return true;
}

/** Puts a loaded project's `takeCaptures` onto its take index. */
export function attachCaptures(takeIndex, saved) {
  if (!saved || typeof saved !== 'object' || Array.isArray(saved)) return;
  Object.assign(captureMapOf(takeIndex), saved);
}

/** Carries `from`'s captures for the takes `to` still holds. */
export function carryCaptures(from, to) {
  const saved = from?.[CAPTURES];
  if (!saved) return;
  Object.keys(saved).forEach((key) => {
    if (Object.prototype.hasOwnProperty.call(to, key)) captureMapOf(to)[key] = saved[key];
  });
}

/** The map to write as the project's `takeCaptures`: left out (undefined)
 *  while empty, so a project that never recorded one is saved as it was. */
export function capturesToSave(takeIndex) {
  const saved = takeIndex?.[CAPTURES];
  return saved && Object.keys(saved).length > 0 ? saved : undefined;
}

/**
 * The rate a batch really recorded at. `capture_fps` is the frame-sequence and
 * direct-to-video setting only: OBS mode records at its own `obs_capture_fps`
 * (60 when unset, as the backend counts it) and AGR at `agr_fps` (0 =
 * `DEFAULT_AGR_FPS`, agr_rate.js). `undefined` when the source doesn't carry
 * the OBS rate (a batch manifest read back after a restart). A manifest's
 * `agr_fps` is the rate the batch resolved, never 0 for an AGR batch, so a
 * batch captured when 0 still meant Capture FPS reads back as it recorded.
 */
export function captureRateOf(mode, { capture_fps, obs_capture_fps, agr_fps } = {}) {
  if (mode === 'obs') return obs_capture_fps === undefined ? undefined : (obs_capture_fps > 0 ? obs_capture_fps : 60);
  if (mode === 'agr') return effectiveAgrFps(agr_fps);
  return capture_fps;
}
