// finish_needs_message.js
// The message that a batch's clips were captured but not finished, because
// FFmpeg or an export folder is missing (finish_needs.js, #440): a toast that
// stays up, and the Capture footer's line. Both go once the Render tab has
// rendered those clips. finish_clips.js decides when to show it and hands in
// its `footer`: `{ text(), set(text), hideBar() }`.

import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';
import { switchNavTab } from './nav.js';
import { openSetting } from './capture_summary_ui.js';
import { finishNeedsSetting } from './finish_needs.js';

let toast = null;
// The clips the message is about: { left, clips, status }, `left` being the
// take folders not rendered yet and `status` the footer line. It outlives the
// toast, which its button or × closes.
let unfinished = null;

/** Takes the message down, whatever it was about. The footer line stays. */
export function clearFinishNeeds() {
  toast?.remove();
  toast = null;
  unfinished = null;
}

/**
 * Says a batch ended with the takes in `folders` not finished, what is
 * missing (`finishNeeds`) and what to do. The toast stays up, since nobody may
 * be watching when a batch ends; it goes once the takes are rendered
 * (`noteRendered`) or at the next batch's check. Its button opens the first
 * setting to fill in, and the footer line stays after it.
 */
export function showFinishNeeds(needs, folders, footer) {
  clearFinishNeeds(); // two batches can end during one slow look
  const clips = folders.length;
  const status = STRINGS.FINISH_NEEDS.status(needs);
  unfinished = { left: folders, clips, status };
  footer.set(status);
  footer.hideBar();
  toast = showToast(STRINGS.FINISH_NEEDS.toast(needs, clips), 'warning', 0, {
    sticky: true,
    action: {
      label: STRINGS.FINISH_NEEDS.SET_IT_UP,
      onClick: () => {
        const { tab, field } = finishNeedsSetting(needs);
        switchNavTab('workspace');
        openSetting(tab, field);
      },
    },
  });
}

/**
 * Called with every jobs snapshot: takes the message down once every clip it
 * is about is rendered, and the footer then says they are ready, if it still
 * said they weren't. `stillToRender(folders)` gives the ones that aren't. A
 * folder counts once it was done, even if its row is removed later.
 */
export function noteRendered(stillToRender, footer) {
  if (!unfinished) return;
  unfinished.left = stillToRender(unfinished.left);
  endIfNothingLeft(footer);
}

/**
 * Called with the backend's `takes_deleted`: a deleted take has nothing left
 * to render, so the message no longer waits for it, nor counts it as ready
 * unless it was rendered first. `sameFolder(a, b)` compares two paths.
 */
export function noteDeleted(takes, sameFolder, footer) {
  if (!unfinished) return;
  for (const { block_folder: gone, rendered } of takes || []) {
    // No block folder: another take of that clip is still on disk.
    const left = unfinished.left.filter((folder) => !gone || !sameFolder(folder, gone));
    if (!rendered) unfinished.clips -= unfinished.left.length - left.length;
    unfinished.left = left;
  }
  endIfNothingLeft(footer);
}

/** Takes the message down with no clip left to render. The footer line, if it
 *  is still the message's, says how many are ready, or with none is the idle one. */
function endIfNothingLeft(footer) {
  if (unfinished.left.length > 0) return;
  const { clips, status } = unfinished;
  clearFinishNeeds();
  // As the look now on words it, which may have changed since.
  if (footer.text() === placesNow(status)) footer.set(clips > 0 ? STRINGS.FINISH.doneSummary(clips, 0, 0) : STRINGS.CAPTURE_CONFIG.STATUS_WAITING);
}
