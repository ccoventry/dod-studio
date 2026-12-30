// clip_menu.js
// What a clip's row can do on the new look's Clips page: its button, and its ⋯ or
// right-click menu. A render's own buttons are today's, in the render list's row for the
// take, pressed where they are, so each works and refuses as it does there.

import { createContextMenu } from './context_menu.js';
import { captureOne, isCaptureBusy, isCaptureStarting } from './capture_pane.js';
import { CLIP_ACTION } from './clip_view.js';
import { askForMissing } from './capture_needs.js';
import { capturedBefore, RUN } from './clips_page_logic.js';
import { locateRenderedVideos, logFrontendEvent, playVideo, revealInExplorer } from './ipc_bridge.js';
import { videoToLocate } from './take_renders.js';
import { deleteTakes } from './render_pane.js';
import { find } from './shell_nodes.js';
import { isTryBusy, TRY_EVENT, tryButtonTitle } from './watch_in_game_logic.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const VIDEO_GONE_TOAST_MS = 8000;

/** The render list's button of `job`'s row, or null while it has none. */
const jobButton = (job, name) =>
  document.querySelector(`#render-jobs-tbody tr[data-job-id="${CSS.escape(job.id)}"] .render-job-${name}-btn`);

const pressAll = (jobs, name) => jobs.forEach((job) => jobButton(job, name)?.click());

/** Cancels the renders of the render list's rows `jobs`. */
export const cancelRenders = (jobs) => pressAll(jobs, 'cancel');

const reveal = (path) => revealInExplorer(path).catch(() => {}); // it toasts and logs its own failure
const play = (path) => playVideo(path).catch(() => {}); // so does this

/** Hands a finished video (`videoOf`) to `show`, wherever it was moved to since, never
 *  another render's that has its name now. */
async function withVideo(video, show) {
  const [now] = await locateRenderedVideos([videoToLocate(video, { bySize: true })]) ?? [video.output_path];
  if (now) show(now);
  else showToast(S.VIDEO_GONE, 'warning', VIDEO_GONE_TOAST_MS);
}

/**
 * @param {object} app  jobsOf(clip) the render list's rows of its newest take,
 *   render(takes), notesFor(clip, folder) what a delete's question says of the take
 *   (clip_takes.js), and showInDemos(clip).
 * @returns {{ run: (clip, view, id) => void, open: (clip, view, at) => void, captureItem: (clip, view) => object }}
 *   run() does what the row's button says; open() shows the menu at `{ at, byKey, onClose }`;
 *   captureItem() is the menu's Capture as it is now.
 */
export function createClipMenu({ jobsOf, render, notesFor, showInDemos }) {
  const menu = createContextMenu();

  const press = (clip, name) => pressAll(jobsOf(clip), name);

  function run(clip, view, id) {
    if (id === CLIP_ACTION.RENDER) render([view.take]);
    if (id === CLIP_ACTION.CANCEL) press(clip, 'cancel');
    if (id === CLIP_ACTION.VIDEO) withVideo(view.video, reveal);
  }

  function tryItem(clip, action, label) {
    const { demo, streak } = clip;
    return {
      label,
      title: tryButtonTitle(action),
      disabled: isTryBusy(),
      onSelect: () => document.dispatchEvent(new CustomEvent(TRY_EVENT, { detail: { action, demo, streak } })),
    };
  }

  /** Why no capture can start now, or ''. */
  function captureReason(view) {
    if (view.locked) return STRINGS.HIGHLIGHTS.SKIPPED_CB_TITLE;
    if (isCaptureStarting()) return S.CHECKING;
    if (isCaptureBusy()) return find('#cancel-batch-btn').disabled ? S.ENDING : S.RUNNING;
    return isTryBusy() ? STRINGS.WATCH_IN_GAME.CAPTURE_WAITS_FOR_TRY : '';
  }

  function captureItem(clip, view) {
    const start = () => {
      logFrontendEvent(S.CAPTURE_ONE_LOG);
      captureOne(clip.streak);
    };
    const ask = () => askForMissing({ mode: RUN.CAPTURE, label: STRINGS.CAPTURE_NEEDS.captureOne, run: start });
    return {
      label: capturedBefore([clip]) ? S.CAPTURE_AGAIN : S.CAPTURE_ONE,
      title: S.CAPTURE_ONE_TITLE, disabled: captureReason(view), onSelect: ask,
    };
  }

  function deleteItem(clip, view) {
    const bin = jobsOf(clip).map((job) => jobButton(job, 'delete-take')).find(Boolean);
    const unlisted = view.take || view.needsScan ? S.NEEDS_SCAN : S.NO_TAKE;
    const reason = bin ? bin.disabled && bin.title : unlisted;
    const remove = () => deleteTakes([view.take.folder], notesFor(clip, view.take.folder));
    return { label: S.DELETE_TAKE, title: S.DELETE_TAKE_TITLE, danger: true, disabled: reason, onSelect: remove };
  }

  function open(clip, view, { at, byKey, onClose }) {
    const W = STRINGS.WATCH_IN_GAME;
    const rendered = view.video || view.failed;
    menu.open({
      at,
      label: S.moreFor(view.name),
      focusFirst: byKey,
      onClose,
      items: [
        captureItem(clip, view),
        view.busy
          ? { label: S.CANCEL_RENDER, onSelect: () => press(clip, 'cancel') }
          : { label: rendered ? S.RENDER_AGAIN : S.RENDER, disabled: view.renderReason, title: view.renderTitle, onSelect: () => render([view.take]) },
        view.failed && { label: S.SHOW_LOG, onSelect: () => press(clip, 'view-log') },
        { separator: true },
        { label: S.PLAY, title: S.PLAY_TITLE, disabled: !view.video && S.NO_VIDEO, onSelect: () => withVideo(view.video, play) },
        { label: S.SHOW_VIDEO, title: S.SHOW_VIDEO_TITLE, disabled: !view.video && S.NO_VIDEO, onSelect: () => withVideo(view.video, reveal) },
        { label: S.OPEN_TAKE, disabled: !view.take && !view.partial && view.renderReason, onSelect: () => reveal(view.partial || view.take.folder) },
        { separator: true },
        tryItem(clip, 'watch', W.WATCH_BUTTON),
        tryItem(clip, 'test', W.TEST_BUTTON),
        { label: S.SHOW_IN_DEMOS, onSelect: () => showInDemos(clip) },
        { separator: true },
        deleteItem(clip, view),
      ],
    });
  }

  return { run, open, captureItem };
}
