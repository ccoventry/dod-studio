// copy_progress.js
// What the page shows while the backend gets demos ready to play: reading one
// to count its entities, making a trimmed copy of one over the engine's limit
// (#207, studio/src-tauri/src/trimmed_demos.rs) or a converted copy of a
// protocol-47 one (#1549, protocol48_demos.rs). Both jobs that do it report
// on one `preview_trim` event (copy_progress.rs), each naming itself:
// - a review (review_copies.rs) shows on the queue's status line
//   (queue_progress.js), which a scan shares;
// - a Launch Preview on a line of its own under Highlight Details' header.
// Never on the button that started it, which keeps its label and so its
// width (#1962). When a preview plays a copy, a toast says so: the command
// that started it returns that line (`toastPreviewCopies`).

import { listen } from '@tauri-apps/api/event';
import { createQueueProgress, queueProgress } from './queue_progress.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** The backend's event: copy_progress.rs's `Report`. */
const PREVIEW_TRIM_EVENT = 'preview_trim';

/** How long the "plays a trimmed copy" toast stays. */
const DONE_TOAST_MS = 8000;

/** The line under Highlight Details' header; `row` is hidden between jobs. */
const PREVIEW_LINE = {
  row: '#preview-progress', text: '#preview-progress-text', spinner: '#preview-progress-spinner', bar: '#preview-progress-bar',
};

/** What one event shows for `job` (`'preview'` or `'review'`): `{ view }` for
 *  the line and bar, `{ toast }` for a done event (a Watch in Game that plays
 *  a converted copy still sends one, watch_in_game.rs; Launch Preview's come
 *  back with its result, `toastPreviewCopies`), or null for an
 *  empty event or the other job's. `pctSoFar`: where the bar is; a later
 *  step of the same demo can measure less, and the bar never goes back. */
export function copyProgressUpdate(payload, job, pctSoFar = 0) {
  const status = payload?.status;
  if (typeof status !== 'string' || !status || payload.job !== job) return null;
  if (payload.done) return { toast: status };
  const { demo, demos, percent } = payload;
  const measured = Number.isFinite(percent);
  return {
    view: {
      text: demos > 1 ? STRINGS.PROGRESS.demoOf(demo, demos, status) : status,
      pct: measured ? Math.max(pctSoFar, percent) : pctSoFar,
      indeterminate: !measured,
    },
  };
}

/** Takes `line` for `job` (`begin`: what queue_progress.js's begin takes, its
 *  `text` shown until the first event), and shows its
 *  events there. Resolves to the function that stops and gives the line back
 *  as it was; never rejects. */
async function watchCopies(job, line, begin) {
  const shown = line.begin(begin);
  let pct = 0;
  const unlisten = await listen(PREVIEW_TRIM_EVENT, (event) => {
    const update = copyProgressUpdate(event.payload, job, pct);
    if (update?.view) {
      pct = update.view.pct;
      line.show(shown, update.view);
    }
    if (update?.toast) showToast(update.toast, 'info', DONE_TOAST_MS);
  }).catch((err) => {
    // The job still runs; only its steps go unshown.
    console.error('Could not listen for preview_trim:', err);
    return () => {};
  });
  return () => {
    unlisten();
    line.end(shown);
  };
}

/** Says in a toast each line a started Launch Preview returned: that it plays
 *  a trimmed or converted copy (demo_preview.rs). Returned with the command's
 *  answer, not sent as an event, which could arrive after the page stopped
 *  listening (#2269). */
export function toastPreviewCopies(lines) {
  if (!Array.isArray(lines)) return;
  for (const line of lines) {
    if (typeof line === 'string' && line) showToast(line, 'info', DONE_TOAST_MS);
  }
}

/** Shows a review getting its demos ready on the queue's status line. */
export function watchReviewCopies() {
  return watchCopies('review', queueProgress(), { text: STRINGS.REVIEW.CHECKING_DEMOS, twoLines: true });
}

let previewLine = null;
let previewsStarting = 0;

/** Whether a Launch Preview is between `watchPreviewCopies` and its end. */
export const previewIsStarting = () => previewsStarting > 0;

/** Shows a Launch Preview getting its demo ready under Highlight Details'
 *  header, until the function it resolves to is called. `onChange` runs
 *  whenever `previewIsStarting` may have changed, so the button can follow. */
export async function watchPreviewCopies(onChange = () => {}) {
  previewLine ??= createQueueProgress({ line: PREVIEW_LINE });
  previewsStarting += 1;
  onChange();
  const stop = await watchCopies('preview', previewLine, { text: STRINGS.HIGHLIGHTS.LAUNCHING });
  return () => {
    stop();
    previewsStarting -= 1;
    onChange();
  };
}
