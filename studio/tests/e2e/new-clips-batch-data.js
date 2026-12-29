// A batch of four clips and the backend's events about it, for new-clips-batch.spec.js.
// The clips are new-clips-page-data.js's; a demo each, so clip n is demo n's first.
import { expect } from './fixtures.js';

/** A word in the row of each ticked clip, in the order the batch records them. */
export const TICKS = ['K98 ×3', 'Garand ×3', 'MP40 ×5', 'stealth'];

export const emit = (page, event, payload) => page.evaluate(([e, p]) => window.__mockEmit(e, p), [event, payload]);

/** A `capture_status` of a running batch. */
export const status = (page, more) => emit(page, 'capture_status', { running: true, status: 'Studio says what it does', index: 0, total: 4, ...more });

/** Ticks the four clips, starts the batch and tells the page its plan. Returns what was
 *  sent to the backend. */
export async function startBatch(page) {
  const box = (word) => page.locator('.clip-item').filter({ hasText: word }).locator('.clip-tick');
  for (const word of TICKS) await box(word).check();
  await page.locator('.clips-run-btn').click();
  const sent = () => page.evaluate(() => window.__mockInvocations.filter((i) => i.cmd === 'start_capture_batch').map((i) => i.args.payload));
  await expect.poll(async () => (await sent()).length).toBe(1);
  const [payload] = await sent();
  await status(page, { stage: 'preparing', total: 4 });
  await emit(page, 'capture_batch_planned', {
    session_id: payload.session_id, can_stop_after_clip: true, clips: payload.streak_uids.map((uid, i) => ({ demo: i + 1, uids: [uid] })),
  });
  return payload;
}

/** The game has recorded the clips before `n` (from 0) and records that one, or with
 *  `seeking` is still on its way to it. */
export async function goTo(page, n, { seeking = false } = {}) {
  for (let i = 0; i <= n; i += 1) {
    await status(page, { stage: 'capturing', index: i, seconds_left: 120 * (4 - i) });
    await emit(page, 'capture_fast_forward_to_clip', { demo_index: i + 1, demo_total: 4, clip_index: 1, clip_count_this_demo: 1, clips_so_far: i, total_batch_clips: 4 });
    if (i < n || !seeking) await emit(page, 'capture_clip_started', { clip: i });
    if (i < n) await emit(page, 'capture_clip_recorded', { clip: i });
  }
}

const OUTCOMES = {
  ok: { captured: true, renderable: true },
  no_frames: { captured: false, clip_verdict: { failed: 'no_frames' } },
  short: { captured: false, cut_short: true, short_take: { video_secs: 3, audio_secs: 12 } },
  left: { captured: false, not_reached: true },
};

/** The backend's last words on the batch: `results` names each clip's outcome and
 *  `settings` is what the takes were captured with (`CaptureSettings`). */
export async function endBatch(page, { session_id }, { results, stoppedFor, endedBy = 'cancel', settings }) {
  const blocks = results.map((result, i) => ({
    demo_name: `demo ${i + 1}`, take_key: `${session_id}/take000${i + 1}`, take_folder: `H:/captures/${session_id}/take000${i + 1}`,
    source_streak_indices: [i], ...OUTCOMES[result],
  }));
  const captured = results.filter((result) => result === 'ok').length;
  await status(page, { stage: 'checking', index: 4 });
  // In the order the backend sends them: the end, then what the check found.
  await emit(page, 'capture_status', { running: false, status: 'Finished', stopped_for: stoppedFor, clips_captured: captured, clips_total: 4 });
  await emit(page, 'capture_takes_verified', {
    session_id, outcome: stoppedFor ? 'stopped' : 'complete', ended_by: endedBy, total_count: 4, captured_count: captured, renderable_count: captured, capture_fps: 120, capture_settings: settings, blocks,
  });
}
