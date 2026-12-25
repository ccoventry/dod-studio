// finish_needs.js
// What "Finish clips automatically" (#440) still needs before it can make a
// video: an FFmpeg to render with and an export folder to put the clip in. It
// is on for a fresh install, where either can still be missing: the capture
// summary strip (#443) says so before a batch, finish_clips.js after one.

import { renderFfmpegFound } from './ipc_bridge.js';

/**
 * `{ ffmpeg, folder }`, true for each one missing to finish a batch with
 * `codec`, or null when nothing is. "Keep as captured" copies the file, so it
 * needs no FFmpeg.
 */
export function finishNeeds({ codec, exportDirs, ffmpegFound }) {
  const ffmpeg = codec !== 'source_copy' && !ffmpegFound;
  const folder = (exportDirs || []).filter(Boolean).length === 0;
  return ffmpeg || folder ? { ffmpeg, folder } : null;
}

// True until a look says otherwise, so the strip never warns on a guess.
let ffmpegFound = true;
// A slow look must not overwrite a newer one's answer.
let looks = 0;

/** Looks for the FFmpeg renders would run now. A look that fails counts as
 *  found: the render itself then says what is wrong. */
export async function lookForFfmpeg() {
  const mine = ++looks;
  const path = document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || null;
  const found = (await renderFfmpegFound(path)) !== false;
  if (mine === looks) ffmpegFound = found;
  return found;
}

/** What the last look found, for text that can't wait for a new one. */
export function ffmpegLastFound() {
  return ffmpegFound;
}
