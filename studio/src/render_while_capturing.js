// render_while_capturing.js
//
// "Render while capturing" (#861): each take a capture batch records is
// rendered as soon as it lands, instead of after the whole batch, and with
// "After a clip is finished" set to delete (#644) it goes once its clip is
// done. The batch holds between clips when the next one wouldn't fit until
// those renders have freed the room.
//
// The backend follows the batch (capture_room_manager.rs): it sends
// `capture_clip_ready` once a take stops growing, runs "Renders at once" of
// them while the capture runs, decides when the batch holds and reports it with
// `capture_room_status`. This module is the setting, queueing each ready take
// through the Render tab's own queue (the same payload the finish step, #440,
// uses), and the status line while the batch holds.
//
// Everything above the page wiring is DOM-free so it can be unit tested
// (render_while_capturing.test.js).
import { listen } from '@tauri-apps/api/event';
import { queueRenderBatch } from './ipc_bridge.js';
import { renderPayloadFor } from './finish_clips.js';
import { markClipCaptured, showCaptureRoomLine } from './capture_pane.js';
import { STRINGS } from './strings.js';
import { getTakeCleanupSetting } from './take_cleanup.js';
import { showToast } from './toast.js';
import { isClearRefusal } from './render_clear_refusals.js';
import { handOver, queueWhenFree } from './render_queue.js';
import { renderSizeText } from './byte_size.js';

/** The line under the setting, from it and "After a clip is finished". */
export function settingHint(enabled, takeChoice) {
  if (!enabled) return STRINGS.RENDER_WHILE_CAPTURING.HINT_OFF;
  return takeChoice === 'delete'
    ? STRINGS.RENDER_WHILE_CAPTURING.HINT_ON_DELETE
    : STRINGS.RENDER_WHILE_CAPTURING.HINT_ON_KEEP;
}

/**
 * Whether a batch short of room may still start because it will hold between
 * clips for renders to free it: the same test `capture_manager.rs` makes
 * before letting the planner route more than the drives hold now.
 */
export function holdsForRoom({ enabled, captureMode, hookRunsBatch, takeChoice }) {
  return !!enabled && captureMode !== 'agr' && !!hookRunsBatch && takeChoice === 'delete';
}

/**
 * The toast for a clip whose render didn't start. Clear Queue taking it is a
 * warning, since nothing is wrong (#1881), and one notice whichever side of
 * the clip's Start the clear landed on: the batch stopping or the list
 * already emptied (#2011). Any other error is an error. `show` is
 * `showToast`.
 */
export function showClipRenderFailure(err, show = showToast) {
  if (isClearRefusal(err)) {
    show(STRINGS.RENDER_WHILE_CAPTURING.CLIP_RENDER_CLEARED, 'warning', 8000);
    return;
  }
  show(STRINGS.RENDER_WHILE_CAPTURING.renderNotStarted(String(err?.message || err || '')), 'error', 8000);
}

/**
 * Queues each ready take's render, one at a time, and starts the Render tab
 * when it isn't running. A scan the user started holds the queue for a
 * moment: the take is tried again. Every other refusal is reported, Clear
 * Queue stopping the batch included (#1881): the take is then not rendered.
 *
 * deps:
 *   queue(payload) -> Promise       queue_render_batch, resolving to its summary
 *   start(summary) -> Promise       start_queued_render, told the summary's
 *                                   `clears` so a Clear Queue in between is
 *                                   refused in its own words (#2011), and its
 *                                   `batches_ended` and `cancels` so a batch
 *                                   that took the clip and ended first is no
 *                                   failure (#2024)
 *   payloadFor(clip) -> { payload } | { skip }
 *   wait(ms) -> Promise             a pause before trying again
 *   onSkip(reason), onError(err)
 */
export function createClipRenderQueue({ queue, start, payloadFor, wait, onSkip, onError, retries = 20 }) {
  let chain = Promise.resolve();

  async function render(clip) {
    const built = payloadFor(clip);
    if (!built.payload) {
      onSkip?.(built.skip);
      return;
    }
    let queued;
    try {
      queued = await queueWhenFree(built.payload, { queue, wait, retries });
    } catch (err) {
      onError?.(err);
      return;
    }
    try {
      await start(queued);
    } catch (err) {
      // A hand-off to a running batch is a success (#1868), and one made
      // while another Start is still checking FFmpeg waits for its outcome
      // (#1881), so any error here means the clip won't render: Clear Queue
      // stopping the batch, or this Start's own refusal.
      onError?.(err);
    }
  }

  return {
    /** `clip` is a `capture_clip_ready` payload. Resolves once it is queued. */
    clipReady(clip) {
      chain = chain.then(() => render(clip));
      return chain;
    },
  };
}

/**
 * The Capture footer's line while the batch holds for space, or for a
 * capture drive that was unplugged (#2014): `drive_gone` says which clip and
 * drive, and once the game holds, how long before the batch stops.
 */
export function roomStatusLine(status, formatSize) {
  if (!status?.state) return null;
  if (status.state === 'drive_gone') {
    const left = status.stops_in_seconds == null ? null : Number(status.stops_in_seconds);
    return status.held
      ? STRINGS.RENDER_WHILE_CAPTURING.driveGoneHeldLine(status.drive, left)
      : STRINGS.RENDER_WHILE_CAPTURING.driveGoneHoldingLine(status.clip, status.drive);
  }
  const short = status.short_bytes ? formatSize(status.short_bytes) : null;
  const eta = Number(status.eta_seconds);
  const minutes = Number.isFinite(eta) && eta > 0 ? Math.max(1, Math.round(eta / 60)) : null;
  return status.state === 'held'
    ? STRINGS.RENDER_WHILE_CAPTURING.heldLine(short, minutes)
    : STRINGS.RENDER_WHILE_CAPTURING.holdingLine(short);
}

/**
 * What the Capture footer shows for `status`: its line, and whether it
 * replaces "Capturing clip N" (only once the game holds: before that clip N
 * still records). `null` clears it.
 */
export function roomLineView(status, formatSize) {
  const text = roomStatusLine(status, formatSize);
  if (!text) return null;
  const held = status.state === 'held' || (status.state === 'drive_gone' && Boolean(status.held));
  return { text, replaces: held };
}

/**
 * The warning for a hold that `status` begins for an unplugged capture drive
 * (#2014), once per hold: `previous` is the status before it. `null` when
 * there is nothing new to say.
 */
export function driveGoneToast(previous, status) {
  if (status?.state !== 'drive_gone' || previous?.state === 'drive_gone') return null;
  return STRINGS.RENDER_WHILE_CAPTURING.driveGoneToast(status.clip, status.drive);
}

// ── Page wiring ──────────────────────────────────────────────────────────────

let enabled = false;
let rendersAtOnce = 1;

function sizeText(bytes) {
  return renderSizeText(bytes, 1);
}

function paint() {
  const box = document.querySelector('#config-render-while-capturing');
  if (box) box.checked = enabled;
  const count = document.querySelector('#config-renders-while-capturing');
  if (count) {
    const renderTab = parseInt(document.querySelector('#render-max-concurrent-input')?.value, 10);
    for (const option of count.options) {
      option.textContent = rendersAtOnceLabel(Number(option.value), renderTab);
    }
    count.value = String(rendersAtOnce);
    // Dimmed, not hidden, while the setting is off (it does nothing then).
    count.disabled = !enabled;
  }
  const hint = document.querySelector('#config-render-while-capturing-hint');
  const choice = document.querySelector('#config-take-after-finish')?.value;
  if (hint) hint.textContent = settingHint(enabled, choice);
}

/** `holdsForRoom` for the settings as they are: the box for what is done with a take
 *  shows "delete" already while that is still being asked about. */
export function rendersMakeRoom() {
  return holdsForRoom({
    enabled,
    captureMode: document.querySelector('#config-capture-mode')?.value,
    hookRunsBatch: document.querySelector('#config-hook-runs-batch')?.checked ?? true,
    takeChoice: getTakeCleanupSetting().take_after_finish,
  });
}

/**
 * "Renders at once" beside the capture: a whole number from 1 to 4, and 1
 * for anything else (settings saved before it existed have none).
 */
export function rendersAtOnceFrom(value) {
  const n = Number(value);
  return Number.isInteger(n) && n >= 1 && n <= 4 ? n : 1;
}

/**
 * The share of the CPU `renders` take beside a capture, in percent. Each one
 * gets the threads one of the Render tab's renders would, so it is
 * renders / the Render tab's number (1 to 8, 2 when unreadable, as the
 * render payload reads it), and never more than all of it: the Render tab's
 * number also caps how many run.
 */
export function cpuSharePercent(renders, renderTab) {
  const tab = Number.isInteger(renderTab) && renderTab >= 1 ? Math.min(8, renderTab) : 2;
  return Math.round((100 * Math.min(renders, tab)) / tab);
}

/** An option's text: the number and the CPU share it takes. */
export function rendersAtOnceLabel(renders, renderTab) {
  return STRINGS.RENDER_WHILE_CAPTURING.atOnceOption(renders, cpuSharePercent(renders, renderTab));
}

/** What settings_sync.js saves. */
export function getRenderWhileCapturing() {
  return { render_while_capturing: enabled, renders_while_capturing: rendersAtOnce };
}

/** What settings_sync.js loads. */
export function setRenderWhileCapturing(value, renders) {
  enabled = !!value;
  rendersAtOnce = rendersAtOnceFrom(renders);
  paint();
}

/** `onSettingsChange` persists the settings when the user changes it. */
export function initRenderWhileCapturing({ onSettingsChange } = {}) {
  paint();
  document.querySelector('#config-render-while-capturing')?.addEventListener('change', (e) => {
    enabled = e.target.checked;
    paint();
    onSettingsChange?.();
  });
  document.querySelector('#config-renders-while-capturing')?.addEventListener('change', (e) => {
    // The batch's start line in the activity log says how many it ran.
    rendersAtOnce = rendersAtOnceFrom(e.target.value);
    onSettingsChange?.();
  });
  document.querySelector('#config-take-after-finish')?.addEventListener('change', paint);
  // Each option's CPU share follows the Render tab's own number.
  document.querySelector('#render-max-concurrent-input')?.addEventListener('input', paint);

  const renders = createClipRenderQueue({
    queue: queueRenderBatch,
    start: (queued) => handOver(queued),
    payloadFor: (clip) => renderPayloadFor([clip.take_folder], clip.capture_fps, clip.capture_mode, { sessionId: clip.session_id }),
    wait: (ms) => new Promise((resolve) => { setTimeout(resolve, ms); }),
    onSkip: (reason) => showToast(
      reason === 'custom_args' ? STRINGS.FINISH.SKIPPED_CUSTOM_ARGS : STRINGS.FINISH.SKIPPED_NO_EXPORT_DIR,
      'warning',
      8000,
    ),
    onError: showClipRenderFailure,
  });

  // The backend only sends this with the setting on, for the batch it was
  // on for when it started.
  listen('capture_clip_ready', (event) => {
    // Before its render is queued: the clip's name and its Rendered mark
    // both look the take up in the take index.
    markClipCaptured(event.payload);
    renders.clipReady(event.payload || {});
  }).catch((err) => console.error('Failed to register capture_clip_ready listener:', err));

  // A take still changing two minutes after its clip stopped: nothing renders
  // it. Its batch can have ended by then, and the next one have its own clip
  // of that number.
  listen('capture_clip_unsettled', (event) => {
    const { clip, batch_ended: batchEnded } = event.payload ?? {};
    showToast(STRINGS.RENDER_WHILE_CAPTURING.clipLeft(clip, batchEnded), 'warning', 12000);
  }).catch((err) => console.error('Failed to register capture_clip_unsettled listener:', err));

  let lastRoomStatus = null;
  listen('capture_room_status', (event) => {
    const status = event.payload;
    const toast = driveGoneToast(lastRoomStatus, status);
    if (toast) showToast(toast, 'warning', 10000);
    lastRoomStatus = status;
    // Through the footer's own line, which redraws every second: written
    // straight to it, the next redraw put "Capturing clip N" back.
    showCaptureRoomLine(roomLineView(status, sizeText));
  }).catch((err) => console.error('Failed to register capture_room_status listener:', err));
}
