// batch_render_settings.js
// What a capture batch's videos are rendered as, kept from its start: Render While
// Capturing renders each clip as it lands and "When a batch finishes" the rest at the
// end, and a setting changed meanwhile must not make one batch's clips differ.
//
// Only what the videos look like is kept: the codecs, the Custom codec's FFmpeg arguments
// and the source FPS. The export folders, FFmpeg and Max Concurrent Renders change no
// picture and are read as they are, so a full drive or a missing FFmpeg can be put right
// while the batch runs.

/** Batches kept: a cancelled one's takes are checked while the next one runs. */
const BATCHES_KEPT = 20;

/**
 * `read()` is the settings on the page now; `canRender(settings, mode)` whether a clip
 * captured in `mode` can be rendered with them.
 */
export function createBatchRenderSettings({ read, canRender }) {
  let kept = [];

  function keep(sessionId, settings = read()) {
    const { codecs, renderFps } = settings;
    kept = [{ sessionId, codecs, renderFps }, ...kept.filter((one) => one.sessionId !== sessionId)].slice(0, BATCHES_KEPT);
  }

  return {
    /** Batch `sessionId` starts: what the page has now is what it renders with. */
    keep: (sessionId) => keep(sessionId),
    /**
     * The settings for batch `sessionId`'s clips captured in `mode`. The page's are taken,
     * and kept from then on, when the batch's own can't render (the Custom codec still had
     * no arguments, say) or this window didn't see it start.
     */
    of(sessionId, mode) {
      const now = read();
      if (!sessionId) return now;
      const own = kept.find((one) => one.sessionId === sessionId);
      if (own && canRender(own, mode)) return { ...now, codecs: own.codecs, renderFps: own.renderFps };
      keep(sessionId, now);
      return now;
    },
  };
}
