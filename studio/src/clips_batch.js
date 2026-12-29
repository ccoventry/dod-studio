// clips_batch.js
// What the new look's Clips page knows of the running batch and the last one, from the
// events today's Capture footer and Last Batch hear too. It listens from Studio's start,
// so a batch started elsewhere, or before the page was opened, is known here. It only
// keeps count: clips_batch_strip.js draws it, and the rows ask it where each clip is.

import { listen } from '@tauri-apps/api/event';
import { isBatchStillRunningInGame, onGameWait } from './batch_catch_up.js';
import { lastBatch, onLastBatch } from './batch_results.js';
import { createClipBatch } from './clip_batch.js';
import { logFrontendEvent, stopBatchAfterClip } from './ipc_bridge.js';
import { isTestBatch } from './obs_test_flag.js';
import { renderBatchNow } from './render_pane.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { isOwnStop } from './takes_shortfall_toast.js';

const S = STRINGS.CLIPS_BATCH;

/** Last Batch's words for a take there is nothing to say of. */
const FINE = ['ok', 'rendered', 'deleted'];

/** `onNews({ rows })` hears each change; `rows`: of where the clips are, too. */
export function createClipsBatch({ onNews }) {
  const batch = createClipBatch();
  let last = null; // lastBatch(), with its `ms` and `uids`
  let ms = null;
  let sent = []; // the uids of the highlights the last batch was to capture
  let closed = null; // when the batch ended that was closed here
  // The renders that ended since the capture batch began, or the last ones alone.
  let renders = null;
  let seenEnd = null;

  /** Whose batch it was: its takes' highlights, or those it was to capture. */
  const uidsOf = ({ rows }) => (rows?.length ? rows.flatMap(({ uids }) => uids) : sent);

  const hear = (event, take) => listen(event, ({ payload }) => {
    take(payload);
    onNews({ rows: true });
  }).catch((err) => console.error(`Failed to register ${event} listener (Clips page):`, err));

  listen('capture_status', ({ payload }) => {
    const before = batch.run();
    const stageBefore = before?.stage;
    const ended = batch.status(payload, { test: isTestBatch() });
    if (ended && !ended.test) {
      ms = ended.ms;
      sent = [...ended.placeOf.keys()];
      if (last) last = { ...last, ms, uids: uidsOf(last) };
    }
    const run = batch.run();
    if (run && !before && !run.test) {
      ms = null;
      sent = [];
      renders = null;
    }
    // It comes many times a second while the demos are read.
    onNews({ rows: !!ended || !before || run?.stage !== stageBefore });
  }).catch((err) => console.error('Failed to register capture_status listener (Clips page):', err));
  hear('capture_batch_planned', batch.planned);
  hear('capture_fast_forward_to_clip', batch.goTo);
  hear('capture_clip_started', batch.started);
  hear('capture_clip_recorded', batch.recorded);
  hear('capture_batch_held', batch.held);
  hear('capture_demo_skipped', batch.skipped);
  hear('capture_room_status', (payload) => batch.room(payload?.state));

  onLastBatch(() => {
    const now = lastBatch();
    last = now && { ...now, ms, uids: uidsOf(now) };
    onNews({ rows: true });
  });

  onGameWait(() => onNews({ rows: false }));

  listen('render_batch_finished', () => setTimeout(() => {
    // render_pane.js has counted it by now, whichever of the two heard first.
    const { ended } = renderBatchNow();
    if (!ended || ended === seenEnd) return;
    seenEnd = ended;
    const before = batch.run() || result() ? renders : null;
    renders = {
      finished: ended.finished + (before?.finished ?? 0),
      failed: ended.failed + (before?.failed ?? 0),
      ms: ended.ms,
      rows: [...(before?.rows ?? []), ...ended.rows],
    };
    onNews({ rows: false });
  })).catch((err) => console.error('Failed to register render_batch_finished listener (Clips page):', err));

  /** The last capture batch, until it is closed here or the next one starts. */
  function result() {
    return last && last.ended !== closed && !batch.run() ? last : null;
  }

  /** What the last batch says of the clip `uid`: `{ text, title, muted, folder }`, `muted`
   *  for one the user's own stop left out and `folder` of a take cut short; or null. */
  function troubleOf(uid) {
    const row = result()?.rows?.find(({ uids }) => uids.includes(uid));
    if (!row) return null;
    const folder = row.captured ? '' : row.folder;
    if (!FINE.includes(row.status)) {
      return { text: row.text, title: row.obs?.text ?? '', captured: row.captured, folder, muted: row.status === 'not_reached' && isOwnStop(row.endedBy) };
    }
    return row.obs && { text: row.obs.text, title: row.obs.title, captured: row.captured, folder, muted: false };
  }

  async function stopAfterClip() {
    const { began, stopping: asked } = batch.run();
    batch.stopping(true);
    onNews({ rows: true });
    try {
      const here = await stopBatchAfterClip();
      if (here && batch.run()?.began === began) {
        batch.stopping(true, true);
        onNews({ rows: true });
      }
    } catch (err) {
      batch.stopping(asked);
      logFrontendEvent(S.stopFailedLog(err));
      showToast(S.stopFailed(err), 'error');
      onNews({ rows: true });
    }
  }

  return {
    run: batch.run,
    position: batch.position,
    spotOf: batch.spotOf,
    canStopAfter: batch.canStopAfter,
    isHeld: batch.isHeld,
    /** Whether a batch from before Studio closed may still capture in the open game. */
    isUnwatched: isBatchStillRunningInGame,
    stopAfterClip,
    result,
    /** The renders that ended since the batch began, or on their own; null once closed. */
    renders: () => renders,
    troubleOf,
    close() {
      closed = last?.ended ?? closed;
      renders = null;
      onNews({ rows: true });
    },
  };
}
