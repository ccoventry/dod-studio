// catch_up_renders.js
//
// Which clips of a batch that ran while Studio was closed still need the render
// the batch would have given them with Studio there: "When a batch finishes"
// (finish_clips.js) runs at a watched batch's end and Render While Capturing as
// its clips land, and neither is caught up on. Nothing here starts a render:
// batch_catch_up.js says how many are left, and where to render them.

import { takeCaptureStates } from './ipc_bridge.js';
import { finishCodecFor, finishCodecsInUse, finishFolders, readSettings } from './finish_clips.js';
import { isHudRender } from './take_renders.js';

/** Whether Studio renders a batch's clips by itself, as the settings are now. */
function rendersByItself() {
  return finishCodecsInUse().length > 0
    || !!document.querySelector('#config-render-while-capturing')?.checked;
}

/** Whether a take's picture has a finished render: Render While Capturing got to
 *  it before Studio closed, and its take was kept. */
function isRendered(state) {
  return (state?.renders || []).some((render) => render.outcome === 'finished'
    && render.may_be_its_render !== false && !isHudRender(render));
}

/**
 * `{ clips, copy }`: how many of `batch`'s clips Studio would have rendered by
 * itself and didn't, and whether that render is only a copy of the take. No clips
 * when the takes are left to the user (what a watched batch then says nothing of
 * either), and when their renders can't be read.
 */
export async function clipsLeftToRender(batch, { enabled = rendersByItself, fetchStates = takeCaptureStates } = {}) {
  const folders = finishFolders((batch.blocks || []).filter((block) => block.captured && !block.rendered));
  if (folders.length === 0 || !enabled()) return { clips: 0, copy: false };
  const states = await fetchStates(folders);
  // A folder that is gone since has nothing left to render.
  const clips = (states || []).filter((state) => state.exists && !isRendered(state)).length;
  const { codec } = finishCodecFor(batch.capture_mode, readSettings().codecs);
  return { clips, copy: codec === 'source_copy' };
}
