// batch_render_settings.js
// What a capture batch's videos are rendered as, kept from its start: Render While
// Capturing renders each clip as it lands and "When a batch finishes" the rest at the
// end, and a setting changed meanwhile must not make one batch's clips differ.
//
// Only what the videos look like is kept: the codecs, the Custom codec's FFmpeg arguments
// and the source FPS. The export folders, the Clip Name Template, FFmpeg, Max Concurrent
// Renders, Renders at once and "When a batch finishes" itself change no picture and are
// read as they are, so a full drive or a missing FFmpeg can be put right while the batch
// runs.
//
// A codec that can't work here (NVENC with no NVIDIA card, a slip in the arguments) can be
// put right too: while no render of the batch has finished well, there is nothing for its
// other clips to differ from.

import { JOB_STATUS } from './render_jobs.js';

/** Batches kept: a cancelled one's takes are checked while the next one runs. */
const BATCHES_KEPT = 20;

/** The stream of a take's HUD video, which has a codec of its own whatever is set. */
const HUD_STREAM = 'HUD ONLY';

const isBatchOf = (sessionId, job) => String(job.take_key || '').startsWith(`${String(sessionId).toLowerCase()}/`);

/** A codec and its arguments in words, for the activity log. */
const inWords = ({ codec, customArgs }) => (codec === 'custom' ? `custom (${customArgs})` : codec);

/**
 * `read()` is the settings on the page now; `codecOf(settings, mode)` the
 * `{ codec, customArgs }` a clip captured in `mode` is rendered with under them; `log`
 * writes to the activity log.
 */
export function createBatchRenderSettings({ read, codecOf, log }) {
  let kept = [];

  function keep(sessionId, { codecs, renderFps } = read(), mode = null) {
    // `failed`: a render with these settings did; `settled`: one finished well with them;
    // `busy`: one of the batch's still may.
    const batch = { sessionId, codecs, renderFps, mode, failed: false, settled: false, busy: false };
    kept = [batch, ...kept.filter((one) => one.sessionId !== sessionId)].slice(0, BATCHES_KEPT);
  }

  function canRender(settings, mode) {
    const { codec, customArgs } = codecOf(settings, mode);
    return codec !== 'custom' || !!customArgs;
  }

  return {
    /** Batch `sessionId` starts: what the page has now is what it renders with. */
    keep: (sessionId) => keep(sessionId),
    /**
     * The settings for batch `sessionId`'s clips captured in `mode`. The page's are taken,
     * and kept from then on, when the batch's own can't render (the Custom codec still had
     * no arguments, say), when they failed and none of its renders finished well or still
     * may, or when this window didn't see it start.
     */
    of(sessionId, mode) {
      const now = read();
      if (!sessionId) return now;
      const own = kept.find((one) => one.sessionId === sessionId);
      const putRight = !!own && own.failed && !own.settled && !own.busy && canRender(now, mode);
      if (own && !putRight && canRender(own, mode)) {
        own.mode = mode;
        return { ...now, codecs: own.codecs, renderFps: own.renderFps };
      }
      if (putRight) {
        const [was, is] = [own, now].map((settings) => inWords(codecOf(settings, mode)));
        if (was !== is) log(`Batch ${sessionId}: its renders with codec ${was} failed and none has finished, so its next clips render with ${is}, as Render Settings has it now`);
      }
      keep(sessionId, now, mode);
      return now;
    },
    /** What came of the batches' renders so far: the Render tab's list, each time it changes. */
    onJobs(jobs) {
      for (const batch of kept.filter((one) => one.mode && !one.settled)) {
        const { codec, customArgs } = codecOf(batch, batch.mode);
        const own = jobs.filter((job) => job.stream !== HUD_STREAM && isBatchOf(batch.sessionId, job));
        // One retried by hand with another codec, or failed with the one before, says
        // nothing of these settings.
        const has = (status) => own.some((job) => job.status === status && job.codec_id === codec
          && (codec !== 'custom' || job.custom_codec_args === customArgs));
        batch.settled = has(JOB_STATUS.FINISHED);
        batch.failed ||= has(JOB_STATUS.ERROR);
        batch.busy = own.some((job) => job.status === JOB_STATUS.QUEUED || job.status === JOB_STATUS.RENDERING);
      }
    },
  };
}
