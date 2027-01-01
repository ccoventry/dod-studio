// batch_results.js
// The Last Batch panel under Highlight Details (#172, decided as D7 in the
// 2026-09-28 review): shown when a capture batch ends and kept until the next
// one starts, so what happened can be checked after walking away from it.
// How it ended, then one row per take: which highlight, whether it landed
// (and whether Render Studio can use it), its size, and its folder.
//
// Fed by capture_pane.js: `batchStarted()` when a batch starts,
// `batchPatched(why)` when it can't jump to its clips,
// `batchEnded(kind, text, { noTakeCheck })` from capture_status, and `batchVerified(payload,
// dispatch)` from capture_takes_verified, in whichever order they arrive.
// In OBS mode, `batchObsClip(report)` from obs_drop_rate.js adds what each
// take lost to OBS's frame drops.
//
// The new look's Clips page says the same in its own list: `lastBatch()` is what it
// reads, and `onLastBatch()` tells it when that changed.
//
// A batch that ran while Studio was closed comes in whole, from the catch-up
// (`batchCaughtUp()`). Only the new look shows that one: styles.css hides the
// panel that says so in today's.
//
// The rows are a snapshot from the take check, so a take Studio deletes later
// (take cleanup, Render While Capturing, Delete Take) comes in through the
// backend's `takes_deleted` event (`startLastBatchDeletes`) and its row stops
// showing a take on disk (#2272). A take deleted by hand outside Studio is
// left as the check saw it: nothing watches the folders.

import { listen } from '@tauri-apps/api/event';
import { revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import { highlightStartSeconds } from './highlight_time.js';
import { clockFloor } from './time_format.js';
import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';
import { gbOrMbText } from './byte_size.js';
import { markFile, startFileMenu } from './file_menu.js';
import { allHighlights } from './set_aside.js';
import { streakUid } from './take_index.js';

/** `kind` of a batch that ran while Studio was closed: how it ended isn't known. */
const UNWATCHED = 'unwatched';

let state = null; // { endedAt, kind, text, noTakeCheck, rows, totals } once a batch ends
// This Studio ran a batch, or was refused one: its line is what the panel shows.
let own = false;
let patchedWhy = ''; // why the batch played patched copies of the demos, if it did
let obsClips = []; // OBS mode: each clip's closing drop-rate report, in order
// Takes Studio deleted since the batch started (`folderKey` -> rendered), kept
// for a take check that ends after its take went (#2272).
let deletedTakes = new Map();
const watchers = []; // onLastBatch()'s

/** A take folder as either spelling of it compares. */
function folderKey(path) {
  return String(path || '').replaceAll('\\', '/').replace(/\/+$/, '').toLowerCase();
}

/** Each row's OBS report, or null: matched by take folder, else by order
 *  (OBS records the takes in the order the panel lists them). */
export function obsForRows(rows, clips) {
  if (!clips?.length) return rows.map(() => null);
  const byFolder = new Map(clips.filter((c) => c.take_folder).map((c) => [folderKey(c.take_folder), c]));
  return rows.map((row, i) => byFolder.get(folderKey(row.folder))
    ?? clips.find((c) => !c.take_folder && c.clip === i + 1)
    ?? null);
}

function panel() {
  return document.querySelector('#batch-results');
}

/** What a take covered: the first highlight's demo, player, kills and time,
 *  how many more were merged into it, and how many of its gaps between
 *  kills it recorded sped up (#831), at the batch's speed. */
export function takeLabel(block, dispatch) {
  const indices = block.source_streak_indices || [];
  const streak = dispatch?.streaks?.[indices[0]];
  if (!streak) return block.demo_name || block.take_key;
  const parts = [block.demo_name];
  if (streak.target_player) parts.push(streak.target_player);
  parts.push(STRINGS.BATCH_RESULTS.kills(streak.kill_count));
  parts.push(clockFloor(highlightStartSeconds(streak)));
  let label = parts.filter(Boolean).join(' · ');
  if (indices.length > 1) label = `${label} ${STRINGS.BATCH_RESULTS.merged(indices.length - 1)}`;
  if (block.ramped_gaps > 0) {
    label = `${label} ${STRINGS.BATCH_RESULTS.rampedGaps(block.ramped_gaps, dispatch?.kill_gaps?.speed ?? 4)}`;
  }
  return label;
}

/** The uids (take_index.js) of the highlights a take covers: the batch's own
 *  record of them when `dispatch` has one (`uids`). */
function uidsOf(block, dispatch) {
  if (dispatch?.uids) return (block.source_streak_indices || []).map((i) => dispatch.uids[i]).filter(Boolean);
  const covered = (block.source_streak_indices || []).filter((i) => dispatch?.streaks?.[i]);
  return covered.map((i) => streakUid(dispatch.demoPaths?.[i], dispatch.streaks[i]));
}

/** The panel's rows and totals from a capture_takes_verified payload. */
export function resultsOf(payload, dispatch) {
  const blocks = payload?.blocks || [];
  const rows = blocks.map((b) => ({
    label: takeLabel(b, dispatch),
    uids: uidsOf(b, dispatch),
    // cut_short: a partial take the batch's end left on disk (#1081), not a
    // clip, with what ended it (`cut_by`); short: one FFmpeg stopped writing
    // mid-clip (#1105).
    // late: OBS started recording after the clip did (#1109).
    // failed / short_plan: what the game reported about the clip (#1401).
    // not_reached: the batch ended before it got to the clip (#1434).
    // skipped: the game skipped the clip's demo, and said why (#2025).
    // no_video: a direct-to-video take with sound and no video, its FFmpeg
    // never started (#2082).
    // rendered: Render While Capturing rendered the take and deleted it, so
    // nothing is left to check, and an aborted batch's take check runs after
    // that (#2111). A take rendered and kept is still on disk and
    // renderable, so it stays 'ok'.
    // obs_salvaged: an OBS take salvaged after OBS's stop failed, cut off
    // where OBS's recording ended (#2066).
    // obs_state_unreadable: an OBS take of a batch caught up on, whose note
    // can't be read, so whether it is whole isn't known.
    // frozen: an OBS take recorded across a game freeze, holding a still
    // picture that long (#2388): captured, with the freeze's length. It
    // comes before short_plan: the freeze is what the row has to say.
    // wrong_size: the game captured another picture size than asked for.
    status: b.wrong_size ? 'wrong_size' : b.started_late_ms ? 'late' : b.short_take ? 'short' : b.cut_short ? 'cut_short'
      : b.obs_salvaged ? 'obs_salvaged'
      : b.obs_state_unreadable && !b.captured ? 'obs_state_unreadable'
      : b.no_video ? 'no_video'
      : b.clip_verdict?.failed && !b.captured ? 'failed'
        : b.skipped_by_game && !b.captured ? 'skipped'
        : b.not_reached ? 'not_reached'
          : !b.captured ? 'missing' : b.freeze_secs?.length ? 'frozen' : b.clip_verdict?.short ? 'short_plan' : b.rendered ? 'rendered' : b.renderable ? 'ok' : 'unrenderable',
    short: b.short_take || null,
    verdict: b.clip_verdict || null,
    wrongSize: b.wrong_size || null,
    lateMs: b.started_late_ms || null,
    freezeSecs: b.freeze_secs?.length ? b.freeze_secs : null,
    cutBy: b.cut_by || null,
    skippedWhy: b.skipped_by_game || null,
    endedBy: payload?.ended_by || null,
    bytes: b.bytes || 0,
    folder: b.take_folder,
    captured: !!b.captured,
    // Render While Capturing rendered the take and deleted it (#861):
    // whatever the row says, nothing is left on disk to size or open.
    rendered: !!b.rendered,
    // Captured and either renderable or already rendered (#2111).
    usable: !!(b.captured && (b.renderable || b.rendered)),
    // Studio deleted the take since the check (#2272): no size, no folder.
    deleted: false,
  }));
  return { rows, totals: totalsOf(rows) };
}

// Statuses whose row has no take to size or open: nothing was written, or
// (rendered) the take was deleted and its folder holds only Studio's own file.
const NO_TAKE = ['missing', 'not_reached', 'skipped', 'rendered'];

/** Whether a row's take is still on disk to size and open: not one of
 *  NO_TAKE, not deleted by Studio since the check (#2272), and not rendered
 *  and deleted while capturing, which a row with a warning of its own
 *  (frozen, short_plan) doesn't say in its status. */
function showsTake(row) {
  return !row.deleted && !row.rendered && !NO_TAKE.includes(row.status);
}

/** The summary's counts from the rows. `onDisk` counts the captured takes
 *  still on disk, so a take Studio deleted, rendered or not, leaves it, and
 *  the bytes are those of the takes still shown (#2272). */
function totalsOf(rows) {
  return {
    takes: rows.length,
    captured: rows.filter((r) => r.captured).length,
    onDisk: rows.filter((r) => r.captured && showsTake(r)).length,
    renderable: rows.filter((r) => r.usable).length,
    bytes: rows.reduce((n, r) => n + (showsTake(r) ? r.bytes : 0), 0),
  };
}

/** The `folderKey`s a `takes_deleted` entry answers to, with whether its clip
 *  had rendered: its own folder and its block's, since a take check names a
 *  take by either (#2272). */
export function deletedTakeKeys(takes) {
  const keys = new Map();
  for (const t of takes || []) {
    for (const folder of [t?.take_folder, t?.block_folder]) {
      if (folder) keys.set(folderKey(folder), !!t.rendered);
    }
  }
  return keys;
}

// Statuses that say the take is on disk and captured; a deleted take's row
// changes from one of them (#2272).
const ON_DISK = ['ok', 'unrenderable', 'short_plan', 'frozen'];

// Captured statuses with a warning the row keeps once Studio deletes the
// take after rendering it: the rendered clip still has what it warns of.
const KEEPS_WARNING = ['short_plan', 'frozen'];

/** One row once Studio deleted its take (#2272): rendered first reads as
 *  "Captured and rendered", as Render While Capturing's deletes before the
 *  check do (#2111), a short clip keeping its warning; deleted unrendered
 *  reads "Captured, take deleted since" and no longer counts as on disk. A
 *  missing row is a take Studio deleted before the check, so it reads the
 *  same. A partial take keeps its status. */
export function rowAfterDelete(row, rendered) {
  if (!ON_DISK.includes(row.status) && row.status !== 'missing') return { ...row, deleted: true };
  if (rendered) {
    return { ...row, status: KEEPS_WARNING.includes(row.status) ? row.status : 'rendered', captured: true, usable: true, deleted: true };
  }
  return { ...row, status: 'deleted', captured: false, usable: false, deleted: true };
}

/** The panel's rows and totals with the takes in `deleted` (`folderKey` ->
 *  rendered) marked, and how many rows that changed. A row already marked,
 *  or one with no take that a delete could change (not reached, skipped, or
 *  found rendered and deleted by the check, #2111), is left as it is. */
export function withDeletedTakes(results, deleted) {
  let changed = 0;
  const rows = results.rows.map((row) => {
    const key = folderKey(row.folder);
    if (row.deleted || !row.folder || !deleted.has(key)) return row;
    if (!showsTake(row) && row.status !== 'missing') return row;
    changed += 1;
    return rowAfterDelete(row, deleted.get(key));
  });
  return { results: { rows, totals: totalsOf(rows) }, changed };
}

/** Marks the rows whose takes went and logs how many changed. */
function applyDeletes(results) {
  const { results: marked, changed } = withDeletedTakes(results, deletedTakes);
  if (changed > 0) logFrontendEvent(STRINGS.BATCH_RESULTS.deletedLog(changed));
  return marked;
}

/** What a batch with no take check adds to its outcome: a cancel's line says
 *  which step it came in; an error's line is in the outcome already, and a
 *  line that only repeats the outcome ("Cancelled") adds nothing. */
export function preGameLine(kind, text) {
  if (kind !== 'cancelled' || !text) return '';
  return `${text}.` === STRINGS.BATCH_RESULTS.outcome(kind) ? '' : text;
}

/** What a row says of its take. */
function rowText(row) {
  const S = STRINGS.BATCH_RESULTS;
  const text = row.lateMs
    ? S.startedLate(row.lateMs)
    : row.short
    ? S.shortTake(row.short.video_secs, row.short.audio_secs)
    : row.status === 'wrong_size' ? S.wrongSize(row.wrongSize)
    : row.status === 'cut_short' ? S.cutShortBy(row.cutBy)
      : row.status === 'not_reached' ? S.notReachedBy(row.endedBy)
      : row.status === 'skipped' ? S.skippedByGame(row.skippedWhy)
      : row.status === 'failed' ? S.clipFailed(row.verdict.failed)
        : row.status === 'frozen' ? S.recordedAcrossFreeze(row.freezeSecs)
        : row.status === 'short_plan'
          ? S.clipShort(row.verdict.short.recorded_secs, row.verdict.short.planned_secs, row.verdict.short.kills_outside)
          : S.STATUS[row.status];
  // A partial take Studio deleted since the check (#2272).
  return row.deleted && !['rendered', 'deleted', ...KEEPS_WARNING].includes(row.status) ? S.deletedSince(text) : text;
}

/** OBS mode: each row's report or null, and the line on those that lost frames, or ''. */
function obsOf(rows) {
  const obs = obsForRows(rows || [], obsClips);
  const measured = obs.filter(Boolean);
  const lagging = measured.filter((o) => o.lagging);
  const line = lagging.length
    ? STRINGS.BATCH_RESULTS.obsSummary(lagging.length, measured.length, placesNow(STRINGS.OBS_DROP_RATE.fix(lagging[0].capture_fps)))
    : '';
  return { obs, measured, line };
}

/** Why the batch played patched copies of the demos, or '' when it didn't. */
const patchedLine = () => (patchedWhy ? STRINGS.BATCH_RESULTS.patched(patchedWhy) : '');

/**
 * The last batch in the words of the panel, or null while there is none to show: when
 * it `ended`, which tells one batch from the next, `outcome`, `noTakeCheck` with its
 * `line`, `patchedLine` (why it played patched copies, or ''), `obsLine`, and `rows`
 * (null until the take check). Each row has its highlights' `uids`, its `status`, what it
 * says (`text`), its `folder` while a take is there to open, and what OBS lost (`obs`:
 * `{ text, title }`) or null.
 */
export function lastBatch() {
  if (!state) return null;
  const S = STRINGS.BATCH_RESULTS;
  const { obs, line } = obsOf(state.rows);
  return {
    ended: state.endedAt, kind: state.kind,
    outcome: state.kind ? placesNow(S.outcome(state.kind, state.text)) : '',
    noTakeCheck: !!state.noTakeCheck,
    line: preGameLine(state.kind, state.text),
    patchedLine: patchedLine(),
    obsLine: line,
    rows: state.rows?.map((row, i) => ({
      uids: row.uids, status: row.status, captured: row.captured, endedBy: row.endedBy, text: rowText(row),
      folder: showsTake(row) ? row.folder : '',
      obs: obs[i]?.lagging ? { text: S.obsCell(obs[i].skipped_pct, obs[i].missed_pct), title: S.obsCellTitle(obs[i].skipped, obs[i].frames, obs[i].missed, obs[i].rendered) } : null,
    })) ?? null,
  };
}

/** Calls `watcher` each time the last batch changed, but not when its panel is closed. */
export function onLastBatch(watcher) {
  watchers.push(watcher);
}

/** Draws a change to the last batch, and says so. */
function changed() {
  render();
  watchers.forEach((watcher) => watcher());
}

function render() {
  const el = panel();
  if (!el) return;
  if (!state) {
    el.hidden = true;
    el.replaceChildren();
    return;
  }
  const S = STRINGS.BATCH_RESULTS;
  el.hidden = false;
  const head = document.createElement('div');
  head.className = 'batch-results-head';
  const title = document.createElement('strong');
  // When an unwatched one ended isn't known, only when it was checked.
  title.textContent = (state.kind === UNWATCHED ? S.titleChecked : S.title)(state.endedAt.toLocaleTimeString());
  const close = document.createElement('button');
  close.type = 'button';
  close.className = 'batch-results-close';
  close.textContent = '✕';
  close.title = S.DISMISS;
  close.addEventListener('click', () => {
    state = null;
    render();
  });
  head.append(title, close);

  const summary = document.createElement('p');
  summary.className = `batch-results-summary batch-results-${state.kind}`;
  const outcome = state.kind ? placesNow(S.outcome(state.kind, state.text)) : '';
  const totals = state.totals
    ? S.totals(state.totals.onDisk, state.totals.takes, gbOrMbText(state.totals.bytes), state.totals.captured - state.totals.renderable)
    : state.noTakeCheck ? preGameLine(state.kind, state.text) : S.CHECKING;
  const { obs, measured: obsMeasured, line: obsLine } = obsOf(state.rows);
  summary.textContent = [outcome, totals, patchedLine(), obsLine].filter(Boolean).join(' ');

  const children = [head, summary];
  if (state.rows?.length) {
    const table = document.createElement('table');
    table.className = 'analyzer-table batch-results-table';
    const body = document.createElement('tbody');
    for (const [i, row] of state.rows.entries()) {
      const tr = document.createElement('tr');
      tr.className = `batch-results-row-${row.status}`;
      const status = document.createElement('td');
      status.textContent = rowText(row);
      const label = document.createElement('td');
      label.textContent = row.label;
      const size = document.createElement('td');
      const noTake = !showsTake(row);
      size.textContent = noTake ? '—' : gbOrMbText(row.bytes);
      const open = document.createElement('td');
      if (!noTake && row.folder) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.textContent = S.OPEN_FOLDER;
        btn.addEventListener('click', () => revealInExplorer(row.folder).catch(() => {})); // revealInExplorer already toasts and logs the failure
        open.append(btn);
        markFile(tr, row.folder);
      }
      const cells = [status, label, size];
      if (obsMeasured.length) {
        const dropped = document.createElement('td');
        const o = obs[i];
        if (o) {
          dropped.textContent = S.obsCell(o.skipped_pct, o.missed_pct);
          dropped.title = S.obsCellTitle(o.skipped, o.frames, o.missed, o.rendered);
          if (o.lagging) dropped.className = 'batch-results-obs-lagging';
        }
        cells.push(dropped);
      }
      tr.append(...cells, open);
      body.append(tr);
    }
    table.append(body);
    const wrap = document.createElement('div');
    wrap.className = 'table-wrapper batch-results-wrap';
    wrap.append(table);
    children.push(wrap);
  }
  el.replaceChildren(...children);
}

/** A new batch: the last one's results go. */
export function batchStarted() {
  own = true;
  state = null;
  patchedWhy = '';
  obsClips = [];
  deletedTakes = new Map();
  changed();
}

/** The batch that runs plays patched copies of the demos, and `why`: the
 *  message that says so is long gone when someone comes back to the PC. */
export function batchPatched(why) {
  patchedWhy = why;
}

/** How the batch ended: `kind` is 'completed', 'cancelled', 'room_stop', 'clip_stop' or 'error'.
 *  `noTakeCheck`: no take check follows (it ended before the game started, or
 *  nothing was left to check, #1899), so the panel shows the footer's line
 *  instead of waiting for one. */
export function batchEnded(kind, text, { noTakeCheck = false } = {}) {
  own = true;
  // No take check: nothing of an earlier batch's rows or totals belongs here,
  // a start refused before any batch began included (deliberate, #1899).
  state = { ...(noTakeCheck ? {} : state || {}), endedAt: new Date(), kind, text: text || '', noTakeCheck };
  changed();
}

/** What landed on disk, from capture_takes_verified. */
export function batchVerified(payload, dispatch) {
  state = { endedAt: new Date(), ...(state || {}), ...applyDeletes(resultsOf(payload, dispatch)) };
  changed();
}

/** A batch that ran while Studio was closed (batch_catch_up.js), its takes checked now.
 *  `demos`: the queue, for the words of the highlights in it. The check can take a while
 *  on a slow drive: a batch started meanwhile is the newer one, and keeps its place. */
export function batchCaughtUp(batch, demos) {
  if (own) return;
  const uids = batch.streak_uids || [];
  const listed = new Map((demos || []).flatMap((demo) => allHighlights(demo).map((streak) => [streakUid(demo.path, streak), streak])));
  obsClips = [];
  const results = resultsOf({ blocks: batch.blocks }, { uids, streaks: uids.map((uid) => listed.get(uid)) });
  state = { endedAt: new Date(), kind: UNWATCHED, text: '', noTakeCheck: false, ...applyDeletes(results) };
  changed();
}

/** Takes Studio just deleted, from `takes_deleted` (#2272). */
function takesDeleted(takes) {
  for (const [key, rendered] of deletedTakeKeys(takes)) deletedTakes.set(key, rendered);
  if (!state?.rows?.length) return;
  const before = state.rows;
  state = { ...state, ...applyDeletes({ rows: state.rows, totals: state.totals }) };
  if (state.rows.some((row, i) => row !== before[i])) changed();
}

/** Listens for the takes Studio deletes, so Last Batch keeps up (#2272), and
 *  gives its takes their right-click menu (#1111). */
export function startLastBatchDeletes() {
  startFileMenu(panel());
  listen('takes_deleted', (event) => takesDeleted(event?.payload))
    .catch((err) => console.error('Failed to register takes_deleted listener (Last Batch):', err));
}

/** OBS mode: one clip's totals, from its closing drop-rate report. */
export function batchObsClip(report) {
  obsClips.push(report);
  if (state) changed();
}
