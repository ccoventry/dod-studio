// capture_history_logic.js
//
// The lines of a highlight's capture history (#439), without the DOM: which
// takes a highlight was captured into, and what each line says given what the
// disk showed. Pure, so the take-gone, shared and old-record cases are tested
// on their own (capture_history_logic.test.js); capture_history.js draws them.

import { STRINGS } from './strings.js';
import { captureOf, capturedAtOf } from './take_record.js';
import { rendersOf as recordedRendersOf, videoToLocate } from './take_renders.js';
import { formatWhen, historyLines } from './render_history.js';
import { killGapsFrom } from './kill_gaps_setting.js';

const MODE_LABELS = () => ({
  frame_sequence: STRINGS.CAPTURE_CONFIG.CAPTURE_MODE_FRAMES,
  direct_to_video: STRINGS.CAPTURE_CONFIG.CAPTURE_MODE_VIDEO,
  obs: STRINGS.CAPTURE_CONFIG.CAPTURE_MODE_OBS,
  agr: STRINGS.CAPTURE_CONFIG.CAPTURE_MODE_AGR,
});

/**
 * Every take `uid` was captured into, newest first, each as
 * `{ takeKey, uids, record, capturedAt, recordedRenders }`: `uids` from the
 * take index, `record` the capture facts beside it (take_record.js), empty for
 * a take recorded before #439, `capturedAt` when it was captured, as far as
 * anything says (capturedAtOf), and `recordedRenders` the videos the project
 * recorded for it (take_renders.js, #1264). A take with no date sorts last.
 */
export function capturesOf(takeIndex, uid) {
  const captures = Object.entries(takeIndex || {})
    .filter(([, uids]) => uids.includes(uid))
    .map(([takeKey, uids]) => ({
      takeKey, uids, record: captureOf(takeIndex, takeKey) || {}, capturedAt: capturedAtOf(takeIndex, takeKey),
      recordedRenders: recordedRendersOf(takeIndex, takeKey),
    }));
  return captures.sort((a, b) =>
    (b.capturedAt || 0) - (a.capturedAt || 0) || b.takeKey.localeCompare(a.takeKey));
}

/** The take folders of `captures`, in order, for one disk check ('' when a
 *  record has no folder, so the answers line up). */
export function folderList(captures) {
  return captures.map((c) => c.record.take_folder || '');
}

/** What the capture settings call the mode `id`. */
export const modeLabel = (id) => MODE_LABELS()[id] || id;

function settingsText(record) {
  const mode = record.capture_mode ? modeLabel(record.capture_mode) : '';
  const fps = record.capture_fps > 0 ? `${record.capture_fps} fps` : '';
  return [mode, fps].filter(Boolean).join(' · ') || STRINGS.CAPTURE_HISTORY.NO_SETTINGS;
}

/** A recorded number as the line shows it ('' when it isn't one). */
const shown = (value) => (Number.isFinite(value) ? String(Math.round(value * 100) / 100) : '');

/** The Scheduled Command `c` as one tooltip line. */
function scheduledText(c) {
  return STRINGS.CAPTURE_HISTORY.scheduledCommand(c.relation === 'After', shown(c.offset_seconds), c.command);
}

/**
 * The "Captured with" line under a take, `{ text, title }`: the full settings
 * the capture used (part of #1085), short on the line, every command in its
 * tooltip. A record from before they existed says "settings not saved" and nothing
 * else: it is never read as a difference.
 */
export function capturedWithText(record) {
  const s = record?.settings;
  const H = STRINGS.CAPTURE_HISTORY;
  if (!s || typeof s !== 'object') return { text: H.capturedWith(H.NOT_SAVED), title: H.NOT_SAVED_TITLE };
  const lines = Array.isArray(s.lines) ? s.lines : [];
  const commands = Array.isArray(s.commands) ? s.commands : [];
  // The speed the gaps played at: a take from when the setting took up to 16x
  // records the number set, not the 4x the game stops at.
  const gaps = killGapsFrom(s.kill_gaps);
  const parts = [
    s.width > 0 && s.height > 0 ? H.size(s.width, s.height) : '',
    shown(s.fov) ? H.fov(shown(s.fov)) : '',
    s.install || '',
    s.hook ? H.hook(s.hook) : H.NO_HOOK,
    H.clipLength(shown(s.before), shown(s.after)),
    gaps.mode === 'fast_forward' ? H.gapsFastForward(shown(gaps.speed), shown(gaps.over_seconds)) : '',
    H.commandCounts(lines.length, commands.length),
  ];
  const title = [
    H.INITIAL_HEADING, ...(lines.length ? lines.map(H.initialLine) : [H.NONE]),
    H.SCHEDULED_HEADING, ...(commands.length ? commands.map(scheduledText) : [H.NONE]),
    H.hash(s.hash || '', s.app_version || ''),
  ].join('\n');
  return { text: H.capturedWith(parts.filter(Boolean).join(' · ')), title };
}

/**
 * Where the take stands: `unknown` (no folder recorded), `checking` (disk
 * answer not in yet: `state` undefined), `unchecked` (the check failed: null),
 * `exists` or `gone`.
 */
function takeStatus(record, state) {
  if (!record.take_folder) return 'unknown';
  if (state === undefined) return 'checking';
  if (state === null) return 'unchecked';
  return state.exists ? 'exists' : 'gone';
}

const sameAttempt = (a, b) => a.started_unix_ms === b.started_unix_ms && a.stream === b.stream;

/**
 * A take's renders, oldest first: every attempt the take folder's history
 * holds (`state.renders`, #438), plus each video the project recorded that
 * the folder no longer shows (its take deleted, #1264), as a finished one.
 */
export function renderEntriesOf(capture, state) {
  const onDisk = state?.renders || [];
  const recordedOnly = (capture.recordedRenders || [])
    .filter((render) => !onDisk.some((attempt) => sameAttempt(attempt, render)))
    .map((render) => ({ ...render, outcome: 'finished' }));
  return [...onDisk, ...recordedOnly].sort((a, b) => a.started_unix_ms - b.started_unix_ms);
}

/** An attempt's key in the answers of `locateRenderedVideos`: its capture's take
 *  key too, as renders of two captures can start in the same millisecond. Not its
 *  path, which a later render can have too and Find Moved Videos can change. */
const videoKey = (takeKey, attempt) => `${takeKey}|${attempt.started_unix_ms}|${attempt.stream}`;

/** Every finished video of `captures` (one disk state each, in order), by its
 *  key, as one `locateRenderedVideos` call asks about it. */
export function videosToLocate(captures, states) {
  return new Map(captures.flatMap((capture, i) => renderEntriesOf(capture, states?.[i])
    .filter((attempt) => attempt.outcome === 'finished' && attempt.output_path)
    .map((attempt) => [videoKey(capture.takeKey, attempt), videoToLocate(attempt, { bySize: true })])));
}

/**
 * Where a finished video is now, given `located` (its key -> current path, or
 * null when it was looked for and not found). Not looked up yet: the disk's own
 * answer for a take-folder attempt, and no video for a recorded one.
 */
function placeOf(takeKey, attempt, located) {
  const key = videoKey(takeKey, attempt);
  if (located.has(key)) {
    const where = located.get(key);
    return where ? { path: where, missing: false } : { path: null, missing: true };
  }
  if (attempt.output_exists === undefined) return { path: null, missing: false };
  return attempt.output_exists ? { path: attempt.output_path, missing: false } : { path: null, missing: true };
}

/** The take's renders, newest first: the attempt's line, the video's path
 *  when it finished and the file is there (or was found again under another
 *  folder), and `missing` when it was moved or deleted and not found. `attempt`
 *  (its video where it is now) and `sizeText` are the line's parts. */
function rendersOf(takeKey, entries, located, formatSize) {
  return [...entries].reverse().map((attempt) => {
    if (attempt.outcome !== 'finished') {
      return { text: historyLines([attempt], formatSize)[0], videoPath: null, missing: false, attempt, sizeText: '' };
    }
    const place = placeOf(takeKey, attempt, located);
    const shown = { ...attempt, output_path: place.path || attempt.output_path, output_exists: !place.missing };
    return {
      text: historyLines([shown], formatSize)[0], videoPath: place.path, missing: place.missing, attempt: shown, sizeText: formatSize(shown.output_size_bytes),
    };
  });
}

/**
 * One line of the list. `state` is the disk's answer for this take (see
 * takeStatus). `labelOfUid(uid)` names another highlight, or returns null
 * when it is no longer in the queue. `located` is a Map of where the videos
 * are now (see placeOf), empty until that answer is in.
 */
export function describeCapture(capture, uid, state, { labelOfUid, formatSize, located = new Map() }) {
  const { takeKey, uids, record, capturedAt } = capture;
  return {
    takeKey,
    record,
    capturedAt,
    when: capturedAt ? formatWhen(capturedAt) : STRINGS.CAPTURE_HISTORY.NO_DATE,
    settings: settingsText(record),
    capturedWith: capturedWithText(record),
    takeName: takeKey.split('/').pop(),
    folder: record.take_folder || null,
    status: takeStatus(record, state),
    shared: uids.filter((other) => other !== uid)
      .map((other) => labelOfUid(other) || STRINGS.CAPTURE_HISTORY.UNKNOWN_HIGHLIGHT),
    renders: rendersOf(takeKey, renderEntriesOf(capture, state), located, formatSize),
  };
}
