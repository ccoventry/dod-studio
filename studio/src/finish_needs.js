// finish_needs.js
// What "Finish clips automatically" (#440) still needs before it can make a
// video: an FFmpeg to render with and an export folder to put the clip in. It
// is on for a fresh install, where either can still be missing: the capture
// summary strip (#443) says so before a batch, finish_clips.js after one.

import { renderFfmpegFound } from './ipc_bridge.js';

/**
 * What is missing to finish a batch with `codec`, or null when nothing is:
 * `{ ffmpeg, folder, copy }`, the first two true for each one missing. `copy`
 * says the clips would be copied as recorded ("Keep as captured"), which
 * needs no FFmpeg. Clips recorded finished (`addsSound`, #1863) do need it, to
 * add their sound.
 */
export function finishNeeds({ codec, exportDirs, ffmpegFound, addsSound = false }) {
  const copy = codec === 'source_copy' && !addsSound;
  const ffmpeg = !copy && !ffmpegFound;
  const folder = (exportDirs || []).filter(Boolean).length === 0;
  return ffmpeg || folder ? { ffmpeg, folder, copy } : null;
}

/** The Configuration tab and field where the first thing missing is set. */
export function finishNeedsSetting(needs) {
  return needs.ffmpeg
    ? { tab: 'tab-path-routing', field: '#ffmpeg-override-path-input' }
    : { tab: 'tab-render-output', field: '#render-export-dir-input' };
}

// True until a look says otherwise, so the strip never warns on a guess.
let ffmpegFound = true;
// A slow look must not overwrite a newer one's answer.
let looks = 0;

/** Looks for the FFmpeg renders would run now and remembers the answer for
 *  `ffmpegLastFound`. A look that fails counts as found: the render itself
 *  then says what is wrong. */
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
